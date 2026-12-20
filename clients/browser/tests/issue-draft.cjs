// Exercise a real player gesture without filing a public issue or disclosing an invite.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');

// The test tab catches a real paste locally. Check every pixel against the preview,
// including browsers that re-encode the PNG on the way to the clipboard.
async function checkScreenshot(page, dialog, mode, deny) {
  await page.bringToFront();
  const frame = dialog.locator('[data-capture] img');
  await frame.waitFor();
  const png = await frame.evaluate(async image => {
    await image.decode();
    const bytes = await (await fetch(image.src)).arrayBuffer();
    return new Uint8Array(bytes).toBase64();
  });
  assert.ok(png.length > 5000, 'Expected a rendered game frame');
  if (process.env.CHECK_REPORT_CAPTURE && mode === 'Demo')
    await fs.writeFile(process.env.CHECK_REPORT_CAPTURE.replace(/\.png$/, '-frame.png'), Buffer.from(png, 'base64'));
  const copy = dialog.getByRole('button', {name: 'Copy screenshot'});
  const save = dialog.getByRole('link', {name: 'Save screenshot'});
  if (await copy.isVisible()) {
    if (!deny) {
      // Hold the actual write promise open. GitHub must wait for it to resolve.
      await copy.evaluate(() => {
        const write = navigator.clipboard.write.bind(navigator.clipboard);
        Object.defineProperty(navigator.clipboard, 'write', {
          configurable: true,
          value: async items => {
            await write(items);
            await new Promise(resolve => { window.finishGesture = resolve; });
          },
        });
      });
      try {
        await copy.click();
        await dialog.evaluate(async () => {
          for (let i = 0; i < 150 && !window.finishGesture; i++)
            await new Promise(resolve => setTimeout(resolve, 20));
        });
        await dialog.getByText('Copying screenshot…').waitFor({ timeout: 2000 });
        assert.equal(await dialog.locator('[data-issue]').evaluate(a => a.inert), true);
        return png;
      } finally {
        await frame.evaluate(() => { delete navigator.clipboard.write; });
      }
    }
    // Reproduce a denied permission without changing the browser profile.
    await copy.evaluate(() => Object.defineProperty(navigator.clipboard, 'write', {
      value: () => Promise.reject(new Error('denied')), configurable: true
    }));
    try { await copy.click(); } finally {
      await frame.evaluate(() => { delete navigator.clipboard.write; });
    }
  } else if (await frame.evaluate(() => isSecureContext)) {
    assert.fail('Expected clipboard support on secure Chromium');
  }
  await save.waitFor({timeout: 5000});
  const downloaded = page.waitForEvent('download');
  await save.click();
  const shot = await downloaded;
  assert.equal(shot.suggestedFilename(), 'game-screenshot.png');
  assert.equal(await shot.failure(), null);
  const stream = await shot.createReadStream();
  const chunks = [];
  for await (const chunk of stream) chunks.push(chunk);
  assert.ok(Buffer.concat(chunks).equals(Buffer.from(png, 'base64')));
  await shot.delete();
  console.log('PASS screenshot', mode, 'PNG and clipboard fallback');
}

async function checkPaste(tab, png) {
  await tab.bringToFront();
  await tab.evaluate(() => {
    document.body.contentEditable = 'true';
    document.body.focus();
    window.pasted = new Promise(resolve => document.addEventListener('paste', event => {
      event.preventDefault();
      resolve(event.clipboardData.files[0]);
    }, {once: true}));
  });
  await tab.keyboard.press('Control+v');
  const identical = await tab.evaluate(async base64 => {
    const blob = await Promise.race([window.pasted, new Promise(resolve => setTimeout(resolve, 3000))]);
    if (blob?.type !== 'image/png') return false;
    const source = await createImageBitmap(new Blob([Uint8Array.fromBase64(base64)], {type: 'image/png'}));
    const pasted = await createImageBitmap(blob);
    const pixels = image => {
      const ctx = new OffscreenCanvas(image.width, image.height).getContext('2d');
      ctx.drawImage(image, 0, 0);
      return ctx.getImageData(0, 0, image.width, image.height).data;
    };
    const a = pixels(source), b = pixels(pasted);
    return a.length === b.length && a.every((channel, i) => channel === b[i]);
  }, png);
  assert.ok(identical, 'Pasted screenshot must match the game frame');
  console.log('PASS paste matches every screenshot pixel');
}

async function checkReport(page, frame, mode, gesture = 'F9') {
  const context = page.context();
  const pageCount = context.pages().length;
  const target = 'https://github.com/odcpw/opencarpet2/issues/new?*';
  const previous = frame.url();
  const requests = [];
  const track = request => {
    if (new URL(request.url()).pathname === '/api/feedback') requests.push(request.method());
  };
  context.on('request', track);
  let referred;
  const intercept = route => {
    referred = route.request().headers().referer ?? '';
    return route.fulfill({ contentType: 'text/html', body: '<title>Draft request</title>' });
  };
  await context.route(target, intercept);
  const message = 'Café + #2 &labels=none';
  const lobby = mode === 'Multiplayer lobby';
  const startTab = () => context.waitForEvent('page', {timeout: 10000});
  let next = lobby ? startTab() : undefined;
  let png;
  const dialog = frame.locator('#playtest-feedback-modal');
  if (gesture === 'menu') {
    await frame.locator('body').press('F10');
    await frame.getByRole('button', {name: 'Report a bug', exact: true}).click();
  } else if (gesture === 'bug' || gesture === 'feedback') {
    await frame.locator('body').press('Backquote');
    await frame.locator('#qc-input').fill(gesture + ' ' + message);
    await frame.locator('#qc-input').press('Enter');
  } else await frame.locator('body').press('F9');
  if (!lobby) {
    await dialog.waitFor();
    if (gesture === 'menu' || gesture === 'feedback')
      png = await checkScreenshot(page, dialog, mode, gesture === 'feedback');
    if (process.env.CHECK_REPORT_CAPTURE && mode === 'Demo' && gesture === 'F9') {
      await dialog.locator('[data-capture] img').waitFor();
      await page.screenshot({path: process.env.CHECK_REPORT_CAPTURE});
    }
    assert.equal(context.pages().length, pageCount, 'A tab opened before the player was ready');
    assert.equal(referred, undefined);
    if (png) {
      await dialog.evaluate(() => { window.finishGesture(); delete window.finishGesture; });
      await dialog.getByText(/^Copied\./).waitFor();
      assert.equal(context.pages().length, pageCount, 'Copy alone must stay in the game');
      assert.equal(referred, undefined);
    }
    next = startTab();
    await dialog.getByRole('link', {name: 'Open GitHub issue'}).click();
  }
  const tab = await next;
  try {
    await tab.waitForLoadState();
    assert.equal(await tab.evaluate(() => window.opener), null);
    assert.equal(referred, '');
    const url = new URL(tab.url());
    assert.equal(url.origin + url.pathname, 'https://github.com/odcpw/opencarpet2/issues/new');
    assert.deepEqual([...url.searchParams.keys()], ['title', 'body']);
    assert.ok(url.searchParams.get('title').includes(mode));
    const body = url.searchParams.get('body');
    assert.ok(body.includes('Steps to reproduce'));
    assert.doesNotMatch(body, /[?&]sid=|https?:|data:image|Guest 1|Wingman1/);
    const params = new URL(previous).searchParams;
    for (const name of ['sid', 'coop']) {
      if (params.has(name)) assert.ok(!body.includes(params.get(name)), 'Leaked ' + name);
    }
    if (mode !== 'Multiplayer lobby') {
      assert.match(body, /Tick: \d+/);
      assert.match(body, /Level: level\.magic_carpet_2\./);
      if (mode === 'Co-op' || mode === 'PvP') assert.match(body, /Players: [2-4]/);
      if (gesture === 'bug' || gesture === 'feedback') assert.ok(body.includes(message));
      assert.equal(await dialog.locator('pre').textContent(), body);
      assert.equal(await dialog.locator('[data-issue]').getAttribute('href'), tab.url());
      if (process.env.CHECK_REPORT_VERSION) assert.ok(body.includes(process.env.CHECK_REPORT_VERSION));
      if (png) {
        await checkPaste(tab, png);
        await page.bringToFront();
      }
      const back = dialog.getByRole('button', {name: 'Back to game'});
      if (gesture === 'F9') await back.press('Escape');
      else await back.click();
      await dialog.waitFor({state: 'detached'});
    }
    assert.equal(frame.url(), previous);
    assert.deepEqual(requests, []);
    assert.equal(await page.locator('vite-error-overlay').count(), 0);
    console.log('PASS GitHub draft', mode, gesture);
  } finally {
    await tab.close();
    await context.unroute(target, intercept);
    context.off('request', track);
  }
}
module.exports = {checkReport};
