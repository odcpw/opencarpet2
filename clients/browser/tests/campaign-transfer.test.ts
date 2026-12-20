import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readCampaignAsset} from '../src/campaign-transfer.ts';
import {gameErrorHeading} from '../src/crash-overlay.ts';

test('a broken body gets a fresh decoder and bypasses the cache on retry', async () => {
  const attempts: (RequestCache | undefined)[] = [];
  const request: typeof fetch = async (_input, init) => {
    attempts.push(init?.cache);
    if (attempts.length > 1) return new Response('complete');
    return new Response(new ReadableStream({
      start(controller) { controller.enqueue(new Uint8Array([65])); },
      pull(controller) { controller.error(new TypeError('network interrupted')); },
    }));
  };
  const result = await readCampaignAsset('/play/demo/menu.gz', 'high', r => r.text(), request);
  assert.equal(result, 'complete');
  assert.deepEqual(attempts, ['default', 'reload']);
});

test('permanent failures and long rate limits name the file and stop', async () => {
  for (const status of [404, 429, 503]) {
    let calls = 0;
    const request = async () => {
      calls++;
      return new Response(null, {status, headers: {'Retry-After':'120'}});
    };
    await assert.rejects(readCampaignAsset('/play/demo/menu.gz', 'low', r => r.blob(), request),
      error => error instanceof Error && error.message.includes('menu.gz') && error.message.includes(String(status)));
    assert.equal(calls, 1);
  }
});

test('browser campaign errors distinguish local failures from a lost server connection', () => {
  assert.equal(gameErrorHeading('WebGL 2 is unavailable', true), 'Graphics unavailable');
  assert.equal(gameErrorHeading('Unable to load /play/demo/menu.gz (HTTP 503)', true), 'Download interrupted');
  assert.equal(gameErrorHeading('WASM failed', true), 'Browser game stopped');
  assert.equal(gameErrorHeading('Failed to fetch', false), 'Game connection failed');
});
