import { test } from 'node:test';
import assert from 'node:assert/strict';
import { issueDraft } from '../src/feedback.ts';
import { wrapCanvasText } from '../src/crash-overlay.ts';

const stepError = 'RuntimeError: step: native status 8: campaign schedule rejected the event: source 93 is not a spell pickup';

test('a public draft contains game diagnostics, never raw host or player data', () => {
  const context = {
    runtime: 'Hosted', mode: 'Co-op', players: 2, tick: 0n, level: 'level.magic_carpet_2.night_spire',
    visual: 'tribute', phase: 'playing', code: 'private-room', session_id: 'private-session',
    path: '/private/save', player: 'private-name', screenshot: 'data:image/png;base64,private',
    recent_errors: ['https://example.test/?key=private'], error: true,
  } as const;
  const { href, body } = issueDraft(context, 'Café + #2 &labels=test?', 'Linux Chrome/140.1 private');
  const url = new URL(href);
  assert.equal(url.origin + url.pathname, 'https://github.com/odcpw/opencarpet2/issues/new');
  assert.deepEqual([...url.searchParams.keys()], ['title', 'body']);
  assert.equal(url.searchParams.get('body'), body);
  assert.equal(url.searchParams.get('title'), '[Bug] Co-op / NightSpire');
  for (const field of ['Hosted', 'Café + #2 &labels=test?', 'Living World', 'Chrome/140', 'Linux',
    'Phase: playing', 'Players: 2', 'Tick: 0', 'Steps to reproduce', 'Expected behavior']) assert.ok(body.includes(field), field);
  assert.doesNotMatch(href, /private|image|example.test/);
});

test('handles empty, offline and international reports without losing diagnostics', () => {
  const context = { runtime: 'WASM', mode: 'Demo', visual: 'indexed', tick: 123n } as const;
  const draft = issueDraft({ ...context, level: '/private/path', phase: 'sid=private' });
  assert.doesNotMatch(draft.href, /private|undefined|null/);
  assert.match(draft.body, /Graphics: classic/);
  for (const text of ['🌋'.repeat(4000), '文'.repeat(2000), 'x'.repeat(9999)]) {
    const {href, body} = issueDraft(context, text);
    assert.ok(href.length <= 1800);
    assert.match(body, /shortened/);
    assert.doesNotMatch(body, /�/);
    assert.match(body, /Tick: 123/);
  }
  assert.match(issueDraft({runtime: 'Arena', mode: 'Solo'}).href, /carpetengine\/issues\/new/);
});

test('wraps the complete RuntimeError on word boundaries inside the crash canvas', () => {
  const width = 640 - 2 * 30;
  const measureWidth = (line: string) => [...line].reduce((sum, letter) => sum + ('i lt:'.includes(letter) ? 5 : 10), 0);
  const lines = wrapCanvasText(stepError, width, measureWidth);
  assert.ok(lines.length > 1);
  assert.ok(lines.every(line => measureWidth(line) <= width));
  assert.equal(lines.join(' '), stepError);
  assert.match(lines.at(-1) ?? '', /source 93 is not a spell pickup$/);
});

test('wraps unbroken text and preserves explicit line breaks', () => {
  const width = 80;
  const measureWidth = (line: string) => [...line].length * 10;
  const token = '🌋'.repeat(20);
  const lines = wrapCanvasText(`Runtime:\n${token}\nRetry`, width, measureWidth);
  assert.ok(lines.every(line => measureWidth(line) <= width));
  assert.equal(lines[0], 'Runtime:');
  assert.equal(lines.slice(1, -1).join(''), token);
  assert.equal(lines.at(-1), 'Retry');
});
