// Start a disposable sim-lobby with the output of vite build --mode gates.
// This test uses independent browser contexts with no campaign or saved data.
import assert from 'node:assert/strict';
import { chromium } from '@playwright/test';
const hub = process.env.GATES_HUB;
assert.ok(hub, 'Set GATES_HUB to the URL of a test sim-lobby');
const browser = await chromium.launch({
  executablePath: process.env.CHROME,
  args: ['--enable-gpu', '--enable-unsafe-swiftshader'],
});
try {
  for (const id of (process.env.GATES_ISLANDS || '1,2,3,4,5').split(',')) {
    for (const mode of ['coop', 'pvp']) {
      const count = Number(process.env.GATES_PLAYERS ?? 2);
      const errors = [];
      const pages = await Promise.all(
        Array.from({ length: count }, async () => {
          const p = await browser.newPage({ viewport: { width: 800, height: 520 } });
          p.on('pageerror', (e) => errors.push(e.message));
          p.on('console', (e) => {
            if (e.type() === 'error') errors.push(e.text());
          });
          p.on('request', (r) => {
            if (r.url().includes('original-api')) errors.push('Retail resource requested');
          });
          p.setDefaultTimeout(35000);
          return p;
        }),
      );
      const [host] = pages;
      try {
        await host.goto(new URL(`gates.html?friends=1&island=${id}`, hub).href);
        await host.check(`input[value="${mode}"]`);
        await host.fill('#pilot', 'Captain');
        await host.click('#play');
        await host.waitForSelector('#copy');
        await host.click('#copy');
        // Clipboard permission and the write can finish after the click resolves.
        await host.locator('#status').filter({ hasText: /Invite copied|Copy this link/ }).waitFor();
        assert.match(host.url(), /room=[A-Z2-9]{4}$/);
        for (const [i, guest] of pages.slice(1).entries()) {
          await guest.goto(host.url());
          await guest.fill('#pilot', 'Guest ' + (i + 1));
          await guest.click('#play');
          await guest.click('#ready');
        }
        await host.click('#ready');
        await host.click('#launch:enabled');
        await Promise.all(
          pages.map((p) =>
            p.waitForFunction(
              (n) => document.querySelector('#sync')?.textContent.includes('LOCKSTEP OK · ' + n + 'P'),
              count,
            ),
          ),
        );
        await host.keyboard.down('w');
        await Promise.all(
          pages.map((p) =>
            p.waitForFunction(
              () => Number(document.querySelector('#fps')?.textContent.split('Tick ')[1]) >= 12,
            ),
          ),
        );
        for (const p of pages) {
          assert.match(await p.textContent('#sync'), /LOCKSTEP OK/);
          assert.equal(new URL(p.url()).searchParams.get('voyage'), id);
          assert.equal(new URL(p.url()).searchParams.get('mode'), mode);
          assert.equal(await p.locator('.gate-hud b').count(), 1);
        }
        assert.deepEqual(errors, []);
        console.log('PASS', id, mode, count);
      } catch (e) {
        console.error(
          await Promise.all(
            pages.map((p) =>
              p
                .locator('body')
                .innerText()
                .then((t) => t.slice(-190))
                .catch(() => ''),
            ),
          ),
          errors.slice(0, 2),
        );
        throw e;
      } finally {
        await Promise.all(pages.map((p) => p.close()));
      }
    }
  }
} finally {
  await browser.close();
}
