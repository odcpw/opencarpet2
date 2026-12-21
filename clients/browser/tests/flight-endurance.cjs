// Measure allocations without keeping WebGL objects alive. Counts are API
// creations minus explicit deletes, not a measurement of driver memory.
const assert = require('node:assert/strict');

function installMonitor() {
  const monitor = window.flightResources = {lost: 0, gl: {}};
  window.addEventListener('webglcontextlost', () => monitor.lost++, true);
  const proto = WebGL2RenderingContext.prototype;
  for (const name of ['Buffer', 'Texture', 'Program', 'VertexArray', 'Framebuffer', 'Renderbuffer']) {
    const made = new WeakSet();
    const create = proto['create' + name], del = proto['delete' + name];
    monitor.gl[name] = 0;
    proto['create' + name] = function (...args) {
      const obj = create.apply(this, args);
      if (obj) { made.add(obj); monitor.gl[name]++; }
      return obj;
    };
    proto['delete' + name] = function (obj) {
      if (made.delete(obj)) monitor.gl[name]--;
      return del.call(this, obj);
    };
  }
}

async function sample(page, frame = page) {
  const session = await page.context().newCDPSession(page);
  try {
    await session.send('HeapProfiler.collectGarbage');
    const { usedSize, backingStorageSize } = await session.send('Runtime.getHeapUsage');
    const values = await frame.evaluate(() => ({
      ...flightResources, tick: Number(originalMetrics.render_tick), level: originalState.level_id,
    }));
    assert.equal(values.lost, 0, 'WebGL context loss');
    assert.ok(values.gl.Texture > 0 && values.gl.Buffer > 0, 'Expected a live renderer');
    return {...values, heapMiB: Math.round(usedSize / 1048576), buffersMiB: Math.round(backingStorageSize / 1048576)};
  } finally { await session.detach(); }
}

async function cycleGraphics(page, count) {
  const menu = page.locator('#quake-console');
  const samples = [];
  for (let i = 0; i < count; i++) {
    for (const look of ['indexed', 'repainted', 'living']) {
      if (!await menu.isVisible()) await page.keyboard.press('F10');
      const choice = menu.locator(`[data-qc="visual ${look}"]`);
      await choice.click();
      await page.waitForFunction(id => document.querySelector(`[data-qc="visual ${id}"]`)?.dataset.active === 'true', look);
      if (await menu.isVisible()) await menu.getByRole('button', {name: 'Close flight menu'}).click();
      assert.ok(await page.locator('#native-menu').isHidden(), 'Live graphics change paused the mission');
      const tick = await page.evaluate(() => Number(originalMetrics.render_tick));
      await page.waitForFunction(t => Number(originalMetrics.render_tick) >= t + 10, tick);
    }
    samples.push(await sample(page));
    console.log('Graphics cycle', i + 1, JSON.stringify(samples.at(-1)));
  }
  if (samples.length > 1) {
    const first = samples[0], last = samples.at(-1);
    assert.ok(last.heapMiB <= first.heapMiB + 32, 'Heap growth across repeated graphics changes');
    assert.ok(last.buffersMiB <= first.buffersMiB + 64, 'Backing storage growth');
    for (const name of ['Texture', 'Program', 'Framebuffer', 'Renderbuffer']) {
      assert.ok(last.gl[name] <= first.gl[name] + 4, 'Unreleased WebGL ' + name);
    }
  }
}

async function soak(players, games, seconds) {
  const begin = Date.now();
  let previous;
  for (;;) {
    const readings = await Promise.all(players.map((p, i) => sample(p, games[i])));
    console.log('Endurance', Math.round((Date.now() - begin) / 1000), JSON.stringify(readings));
    if (previous) for (const [i, r] of readings.entries()) {
      assert.ok(r.tick > previous[i].tick, 'Stalled player ' + i);
      assert.equal(await games[i].evaluate(() => originalState.coop.human_count), players.length);
    }
    previous = readings;
    const remaining = seconds * 1000 - (Date.now() - begin);
    if (remaining <= 1000) break;
    await players[0].waitForTimeout(Math.min(30000, remaining));
  }
}

function trackGameStream() {
  const NativeSocket = WebSocket;
  window.gameStreams = [];
  const fetch = window.fetch.bind(window);
  window.snapshotReads = 0;
  window.fetch = (resource, ...args) => {
    const url = new URL(resource instanceof Request ? resource.url : resource, location.href);
    if (['/original-api/world-packet', '/original-api/terrain'].includes(url.pathname)) window.snapshotReads++;
    return fetch(resource, ...args);
  };
  window.WebSocket = class extends NativeSocket {
    constructor(...args) {
      super(...args);
      if (new URL(this.url).pathname !== '/original-api/stream') return;
      window.gameStreams.push(this);
      // Count from the handshake. A WAN burst may have filled part of
      // the window by the time the test pauses the deflate reader.
      this.received = this.decoded = this.peak = 0;
      this.addEventListener('message', e => {
        if (typeof e.data !== 'string') {
          this.received++;
          this.peak = Math.max(this.peak, this.received - this.decoded);
        }
      });
    }
    send(data) {
      if (this.received && typeof data === 'string' && data.startsWith('{')) {
        const message = JSON.parse(data);
        if (Number.isInteger(message.decoded)) this.decoded = message.decoded;
      }
      super.send(data);
    }
  };
}

// Pause only the guest's deflate reader. Commands, network delivery and
// the host simulation stay live, so a growing decoder queue is observable.
async function checkSlowStream(host, guest) {
  await guest.evaluate(() => {
    const socket = window.gameStreams.at(-1);
    if (socket?.readyState !== WebSocket.OPEN) throw new Error('Missing guest stream');
    const original = Response.prototype.arrayBuffer;
    const gate = new Promise(resolve => {
      window.resumeDecoder = () => { Response.prototype.arrayBuffer = original; resolve(); };
    });
    Response.prototype.arrayBuffer = async function () {
      if (!this.url) {
        window.decoderPaused = true;
        await gate;
      }
      return original.call(this);
    };
    window.decoderPaused = false;
    window.snapshotReads = 0;
  });
  try {
    await guest.waitForFunction(() => {
      const socket = window.gameStreams[0];
      return window.decoderPaused && socket.received - socket.decoded >= 4;
    }, null, {timeout: 10000});
    const start = await host.evaluate(() => Number(window.originalMetrics.render_tick));
    await host.waitForFunction(t => Number(window.originalMetrics.render_tick) >= t + 60, start);
    const queue = await guest.evaluate(() => {
      const socket = window.gameStreams[0];
      return [socket.received - socket.decoded, socket.peak];
    });
    assert.deepEqual(queue, [4, 4], 'Unexpected decoder window during stall');
  } finally {
    await guest.evaluate(() => window.resumeDecoder());
  }
  const target = await host.evaluate(() => Number(window.originalMetrics.render_tick));
  await guest.waitForFunction(t => Number(window.originalMetrics.render_tick) >= t, target);
  assert.deepEqual(await guest.evaluate(() => [
    window.gameStreams.length, window.gameStreams[0].readyState, window.snapshotReads,
  ]), [1, 1, 0], 'Guest replaced the stream or fell back to HTTP');
  console.log('PASS stalled guest caught up on the same socket after 60 host ticks');
}

async function reconnect(frame, players) {
  const before = await frame.evaluate(() => {
    const socket = window.gameStreams.at(-1);
    if (socket?.readyState !== WebSocket.OPEN) throw new Error('Guest stream was not open');
    window.snapshotReads = 0;
    socket.close(1000, 'Test interruption');
    return window.gameStreams.length;
  });
  await frame.waitForFunction(n => window.gameStreams.length > n &&
    window.gameStreams.at(-1)?.readyState === WebSocket.OPEN, before, { timeout: 30000 });
  const resumed = await frame.evaluate(() => Number(window.originalMetrics.render_tick));
  await frame.waitForFunction(({t, players}) => Number(window.originalMetrics.render_tick) >= t + 20 &&
    window.originalState.coop.human_count === players, {t: resumed, players}, { timeout: 30000 });
  assert.equal(await frame.evaluate(() => window.gameStreams.at(-1).url === window.gameStreams[0].url), true);
  assert.equal(await frame.evaluate(() => window.snapshotReads), 0, 'HTTP snapshot raced the replacement stream');
  console.log('PASS guest stream recovered in flight');
}

module.exports = { trackGameStream, checkSlowStream, reconnect, installMonitor, sample, cycleGraphics, soak };
