// Run with a real player. Replace the absent hardware, observe the existing
// worker/socket boundary and leave the simulation and replies untouched.
const assert = require('node:assert/strict');

function installController() {
  const probe = window.flightProbe = { buttons: [], commands: [] };
  Object.defineProperty(navigator, 'getGamepads', { value: () => [{
    connected: true, mapping: 'standard', axes: [0, 0, 0, 0],
    buttons: Array.from({ length: 16 }, (_, i) =>
      ({ pressed: !!probe.buttons[i], value: probe.buttons[i] ?? 0 })),
  }] });
  const post = Worker.prototype.postMessage;
  Worker.prototype.postMessage = function (message, ...args) {
    if (message?.input) probe.commands.push(message.input);
    return post.call(this, message, ...args);
  };
  const send = WebSocket.prototype.send;
  WebSocket.prototype.send = function (message) {
    if (typeof message === 'string' && new URL(this.url).pathname === '/original-api/stream') {
      const packet = JSON.parse(message);
      if (packet.kind === 'input') probe.commands.push(packet.data.command);
    }
    return send.call(this, message);
  };
}

async function checkHands(page, frame = page) {
  await page.bringToFront();
  if (!await frame.evaluate(() => !!document.pointerLockElement)) await frame.locator('#original').click();
  await frame.waitForFunction(() => !!document.pointerLockElement);
  const ticks = async count => {
    const start = await frame.evaluate(() => Number(originalMetrics.render_tick));
    await frame.waitForFunction(goal => Number(originalMetrics.render_tick) >= goal, start + count);
  };
  for (const [device, hand, index] of [['mouse', 'left', 6], ['pad', 'left', 6], ['pad', 'right', 7]]) {
    await ticks(4);
    await frame.evaluate(() => { flightProbe.commands.length = 0; });
    if (device === 'mouse') await page.mouse.down();
    else await frame.evaluate(i => { flightProbe.buttons[i] = 1; }, index);
    await ticks(24);
    if (device === 'mouse') await page.mouse.up();
    else {
      // Check the actual next gamepad poll. Five server ticks can arrive
      // in a burst when a browser is catching up after a slow render.
      const released = await frame.evaluate(i => new Promise(resolve => {
        flightProbe.buttons[i] = 0;
        requestAnimationFrame(() => resolve(flightProbe.commands.at(-1)));
      }), index);
      assert.ok(released && !released['cast_' + hand + '_held'], 'pad ' + hand + ' waited past its release frame');
    }
    await ticks(5);
    const messages = await frame.evaluate(() => flightProbe.commands);
    const press = 'cast_' + hand, held = press + '_held';
    assert.equal(messages.filter(c => c[press]).length, 1, device + ' ' + hand + ' repeated press');
    assert.ok(messages.some(c => c[held] && !c[press]), device + ' lost held state');
    assert.ok(!messages.at(-1)[held] && !messages.at(-1)[press], device + ' lost release');
  }
  console.log('PASS physical press, sustain and release on mouse and both triggers');
}

module.exports = { installController, checkHands };
