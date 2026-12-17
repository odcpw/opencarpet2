// Run against a disposable web hub with the intro enabled and three free solo sessions.
import assert from 'node:assert/strict';
import { chromium } from '@playwright/test';

const hub = process.env.MC2_TEST_HUB;
assert.ok(hub, 'Set MC2_TEST_HUB to the URL of a test hub');
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ['--autoplay-policy=document-user-activation-required'],
});
try {
  for (const [choice, visual, presentation] of [
    ['living', 'tribute', 'tribute'], ['repainted', 'repainted', 'repainted'], ['classic', 'indexed', 'original'],
  ]) {
    const password = process.env.MC2_TEST_INVITE;
    const page = await browser.newPage(password ? { httpCredentials: { username: 'pilot', password } } : {});
    // Observe the real output without resuming a context or generating a gesture in the game.
    await page.addInitScript(() => {
      const connect = AudioNode.prototype.connect;
      AudioNode.prototype.connect = function (destination, ...args) {
        const result = connect.call(this, destination, ...args);
        if (destination === this.context.destination) {
          const analyser = this.context.createAnalyser();
          connect.call(this, analyser);
          const samples = new Float32Array(analyser.fftSize);
          const timer = setInterval(() => {
            analyser.getFloatTimeDomainData(samples);
            if (samples.some(sample => Math.abs(sample) > 0.001)) window.heardIntro = true;
            if (window.heardIntro) clearInterval(timer);
          }, 25);
        }
        return result;
      };
    });
    await page.goto(hub);
    await page.getByRole('radiogroup', { name: 'Campaign graphics' }).waitFor();
    assert.equal(await page.getByRole('radio', { name: 'Living World' }).isChecked(), true);
    if (choice !== 'living') await page.locator(`label[for="look-${choice}"]`).click();
    await page.getByRole('button', { name: 'Play Magic Carpet II' }).click();
    await page.waitForURL(url => url.pathname === '/mc2/', { timeout: 135_000 });
    assert.equal(new URL(page.url()).searchParams.get('visual'), visual);
    await page.waitForFunction(() => window.heardIntro, null, { timeout: 15_000 });
    assert.equal(await page.locator('body').getAttribute('data-presentation'), presentation);
    assert.equal(await page.getByRole('button', { name: 'Enable sound' }).count(), 0);
    await page.close();
  }
} finally {
  await browser.close();
}
