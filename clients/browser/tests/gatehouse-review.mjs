import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { chromium } from '@playwright/test';

const output = process.env.GATEHOUSE_PROOF;
if (!output?.startsWith('/')) throw new Error('Set GATEHOUSE_PROOF to an absolute output directory.');
await mkdir(output, { recursive: true });
const url = process.env.GATEHOUSE_URL ?? 'http://127.0.0.1:8905/gatehouse.html';
const cpu = process.env.GATEHOUSE_RENDERER === 'cpu';
const browser = await chromium.launch({ executablePath: process.env.GATEHOUSE_CHROME ?? '/opt/google/chrome/chrome', headless: true,
  args: cpu ? ['--disable-webgl', '--disable-gpu', '--disable-dev-shm-usage']
    : ['--ozone-platform=x11', '--enable-gpu', '--use-gl=angle', '--use-angle=gl', '--disable-dev-shm-usage'] });
const errors = [], results = [];
const observe = page => {
  page.on('pageerror', error => errors.push(String(error)));
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
};
const readMetrics = page => page.evaluate(() => window.gatehouseMetrics);
const waitFor = (page, predicate, value) => page.waitForFunction(predicate, value, { timeout: 15000 });
const sample = page => page.evaluate(() => new Promise(resolve => {
  const frames = [], start = performance.now();
  let previous = start, peakDebris = 0;
  const frame = now => {
    frames.push(now - previous);
    peakDebris = Math.max(peakDebris, window.gatehouseMetrics.fragments);
    previous = now;
    if (now - start < 2100) requestAnimationFrame(frame);
    else {
      const ordered = [...frames].sort((a, b) => a - b);
      resolve({ frames: frames.length, fps: frames.length * 1000 / (now - start),
        p95: ordered[Math.ceil(ordered.length * .95) - 1], max: ordered.at(-1), peakDebris });
    }
  };
  requestAnimationFrame(frame);
}));
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  observe(page);
  await page.goto(url);
  await waitFor(page, () => window.gatehouseMetrics?.fps > 1 && window.gatehouseMetrics.assets >= 30);
  const initial = await readMetrics(page);
  if (cpu) {
    assert.equal(initial.gpu, 'Canvas 2D · CPU');
    assert.equal(await page.evaluate(() => document.createElement('canvas').getContext('webgl2')), null);
    assert.ok(initial.width < 1440, 'software canvas should have a smaller drawing budget');
  } else {
    assert.doesNotMatch(initial.gpu, /Canvas 2D|SwiftShader|llvmpipe|software/i);
  }
  for (const design of [0, 1, 2]) {
    await page.locator(`[data-design="${design}"]`).click();
    for (const mode of ['smooth', 'voxel']) {
      await page.locator('#' + mode).click();
      await page.locator('#close').click();
      await page.waitForTimeout(900);
      await page.screenshot({ path: `${output}/${design}-${mode}-close.jpg` });
      const close = await sample(page);
      if (cpu && mode === 'voxel') {
        const blackFraction = await page.locator('#view').evaluate(canvas => {
          const { width, height } = canvas;
          const pixels = canvas.getContext('2d').getImageData(
            Math.floor(width * .35), Math.floor(height * .25), Math.floor(width * .3), Math.floor(height * .42)).data;
          let black = 0;
          for (let i = 0; i < pixels.length; i += 4)
            if (pixels[i] < 7 && pixels[i + 1] < 7 && pixels[i + 2] < 7) black++;
          return black / (pixels.length / 4);
        });
        assert.ok(blackFraction < .035, 'voxel shading must retain the wall colors');
      }
      await page.locator('#fly').click();
      await waitFor(page, () => window.gatehouseMetrics?.flying);
      const flight = await sample(page);
      assert.ok(close.fps > 24 && flight.fps > 24, JSON.stringify({ design, mode, close, flight }));
      await page.screenshot({ path: `${output}/${design}-${mode}-flight.jpg` });
      const result = { ...await readMetrics(page), close, flight };
      if (mode === 'voxel') {
        await page.locator('#close').click();
        // Measure the frame that contains the mutation as well as active debris.
        const impact = await page.evaluate(() => {
          const button = document.querySelector('#blast');
          return new Promise(resolve => {
            const frame = start => {
              button.click();
              requestAnimationFrame(next => resolve(next - start));
            };
            requestAnimationFrame(frame);
          });
        });
        await waitFor(page, () => window.gatehouseMetrics?.removed > 500 && window.gatehouseMetrics.fragments > 500);
        result.damage = { ...await readMetrics(page), impactFrameMs: impact };
        await page.screenshot({ path: `${output}/${design}-impact.jpg` });
        result.debris = await sample(page);
        assert.ok(result.debris.fps > 24, JSON.stringify({ design, debris: result.debris }));
        await page.locator('#reset').click();
        await waitFor(page, () => window.gatehouseMetrics?.removed === 0 && window.gatehouseMetrics.fragments === 0);
      }
      results.push(result);
      await page.locator('#close').click();
    }
  }
  await page.close();
  const touch = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const phone = await touch.newPage();
  observe(phone);
  await phone.goto(url);
  await waitFor(phone, () => window.gatehouseMetrics?.fps > 1 && window.gatehouseMetrics.assets >= 30);
  await phone.locator('#voxel').tap();
  await phone.locator('#blast').tap();
  await waitFor(phone, () => window.gatehouseMetrics?.removed > 500);
  await phone.locator('#reset').tap();
  await phone.locator('#hide').tap();
  assert.equal(await phone.locator('#settings').isVisible(), false);
  await phone.screenshot({ path: output + '/phone.jpg' });
  await touch.close();
  assert.deepEqual(errors, []);
  await writeFile(output + '/metrics.json', JSON.stringify(results, null, 2));
  for (const entry of results) console.log(entry.design, entry.mode, {
    close: entry.close, flight: entry.flight, drawP95: entry.drawP95, calls: entry.calls, triangles: entry.triangles,
    ...(entry.damage && { removed: entry.damage.removed, detached: entry.damage.detached,
      impactMs: entry.damage.impactMs, impactFrameMs: entry.damage.impactFrameMs, debris: entry.debris }),
  });
} finally { await browser.close(); }
