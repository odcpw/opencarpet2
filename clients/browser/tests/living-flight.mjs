// Standalone smoke check. Supply an isolated campaign bridge, never a live
// player's session. Playwright deletes the downloaded clips on context close.
import assert from 'node:assert/strict';
import { stat } from 'node:fs/promises';
import { chromium } from '@playwright/test';

const [base, map = '3'] = process.argv.slice(2);
if (!base || !/^([1-9]|[12]\d|30)$/.test(map)) throw Error('Pass a local campaign bridge URL and optional mission (1–30)');
const url = new URL('/original.html', base);
assert.ok(['127.0.0.1','localhost','[::1]'].includes(url.hostname));
url.search = new URLSearchParams({automation:'1', solo:'1', visual:'living', aspect:'wide', map});
const browser = await chromium.launch({executablePath: process.env.CHROME, args:['--enable-gpu']});
try {
  const page = await browser.newPage({viewport:{width:1920,height:1200}, acceptDownloads:true});
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.goto(url.href);
  await page.waitForFunction(() => window.originalMetrics?.packets >= 10, null, {timeout:90000});
  const size = () => page.locator('#original').evaluate(canvas => [canvas.width,canvas.height]);
  const original = await size();
  const key = () => page.keyboard.press('Shift+F8');
  const tools = () => page.keyboard.press('F10');
  const button = name => page.getByRole('button', {name,exact:true}).click();
  async function download(action) {
    const [clip] = await Promise.all([page.waitForEvent('download'), action()]);
    assert.match(clip.suggestedFilename(), /^Living-World-.*\.(webm|mp4)$/);
    assert.ok((await stat(await clip.path())).size > 1024);
    return clip.suggestedFilename();
  }
  await key();
  await page.waitForFunction(() => document.querySelector('#flight-status')?.textContent.includes('0:01'));
  const recorded = await size();
  const first = await download(key);
  assert.deepEqual(await size(), original);
  await tools();
  assert.equal(await download(() => page.getByText('Save last clip',{exact:true}).click()), first);
  await button('Record flight');
  await page.waitForFunction(() => document.querySelector('#flight-status')?.textContent.includes('0:01'));
  const second = await download(() => button('Stop & save'));
  assert.notEqual(second, first);
  // Decode the new object URL after the old one has been revoked.
  const result = await page.evaluate(async () => {
    const video = document.createElement('video'), canvas = document.querySelector('#original');
    video.src = document.querySelector('#quake-console a[download]').href;
    video.muted = true;
    await video.play();
    const frame = await new Promise((resolve,reject) => {
      const timeout = setTimeout(() => reject(Error('No decoded video frame')),5000);
      video.requestVideoFrameCallback(() => {
        clearTimeout(timeout);
        resolve([video.videoWidth,video.videoHeight]);
      });
    });
    video.pause();
    return {frame, size:[canvas.width,canvas.height], gpu:window.originalMetrics.gpu};
  });
  assert.deepEqual(result.size, original);
  assert.deepEqual(result.frame, recorded);
  assert.deepEqual(errors, []);
  console.log({map, ...result, first, second});
} finally {
  await browser.close();
}
