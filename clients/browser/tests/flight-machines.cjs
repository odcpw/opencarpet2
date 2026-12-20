// Use disposable guest browsers forwarded over SSH. The host always runs
// here. A guest endpoint is one local port forwarding one loopback CDP port.
const assert = require('node:assert/strict');
const {chromium} = require('@playwright/test');

async function openPlayers(host, count, options) {
  const ports = count > 1 ? process.env.MC2_TEST_GUEST_PORTS?.split(',') ?? [] : [];
  if (ports.length) {
    assert.equal(ports.length, count - 1, 'Provide one debugging port per guest');
    assert.equal(new Set(ports).size, ports.length, 'Guest ports must be distinct');
    for (const port of ports) assert.ok(/^[1-9][0-9]{0,4}$/.test(port) && Number(port) <= 65535);
  }
  const guests = [];
  const pages = [];
  const close = async () => {
    await Promise.allSettled(pages.map(page => page.close()));
    await Promise.allSettled(guests.map(browser => browser.close()));
  };
  try {
    for (const port of ports) {
      guests.push(await chromium.connectOverCDP('http://127.0.0.1:' + port));
    }
    for (let i = 0; i < count; ++i) {
      pages.push(await (guests[i - 1] ?? host).newPage(options));
    }
    // Sample before anyone visits the lobby so calibration doesn't buy
    // the game any extra time to prepare the world before Launch.
    const offsets = guests.length ? await clocks(pages) : pages.map(() => 0);
    const firstPaint = (frame, index, launchEpoch) => frame.evaluate(start =>
      performance.timeOrigin + performance.getEntriesByName('first-flight-paint')[0].startTime - start,
      launchEpoch + offsets[index]);
    return {pages, firstPaint, close};
  } catch (error) {
    await close();
    throw error;
  }
}

// Different machines have different wall clocks. Estimate each offset with
// the lowest round-trip sample. Half that trip bounds the timing uncertainty
// if the remote clock doesn't jump between here and the first frame.
async function clocks(players) {
  const estimates = await Promise.all(players.map(async page => {
    let best = {rtt: Infinity};
    for (let i = 0; i < 7; ++i) {
      const begin = performance.now();
      const stamp = await page.evaluate(() => performance.timeOrigin + performance.now());
      const rtt = performance.now() - begin;
      if (rtt < best.rtt) best = {rtt, offset: stamp - (performance.timeOrigin + begin + rtt / 2)};
    }
    return best;
  }));
  console.log('Clock sample round trips (ms)', estimates.map(v => v.rtt.toFixed(1)));
  return estimates.map(v => v.offset);
}

module.exports = {openPlayers};
