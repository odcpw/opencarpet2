import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildOriginalFeedbackContext, feedbackEndpoint, formatFeedback, installFeedbackErrorCapture,
  sanitizeScreenshotDataUrl } from '../src/feedback.ts';
import { wrapCanvasText } from '../src/crash-overlay.ts';

const stepError = 'RuntimeError: step: native status 8: campaign schedule rejected the event: source 93 is not a spell pickup';

test('resolves same-origin, bridge and explicit endpoints', () => {
  assert.equal(feedbackEndpoint({port:'443', hostname:'example.test'}), '/api/feedback');
  assert.equal(feedbackEndpoint({port:'8088', hostname:'example.test'}), 'http://example.test:8080/api/feedback');
  assert.equal(feedbackEndpoint({port:'8088', hostname:'::1'}), 'http://[::1]:8080/api/feedback');
  assert.equal(feedbackEndpoint({port:'8088', hostname:'example.test'}, '/custom'), '/custom');
});

test('formats and sanitizes fields and context', () => {
  const context: { tick: bigint; self?: unknown } = {tick: 12n}; context.self = context;
  const result = formatFeedback({author:'  Alice\u0000 ', category:' Bug ', title:' Title ', description:' Details\nnext ', context});
  assert.deepEqual(result, {author:'Alice', category:'Bug', title:'Title', description:'Details\nnext', context:{tick:'12', self:'[circular]'}});
  assert.equal(formatFeedback({...result, title:'x'.repeat(250)}).title.length, 200);
});

test('includes the bridge crash status in the report when no live frame is available', () => {
  const status = {
    level_id: 'level.magic_carpet_2.revealed_way',
    phase: 'playing',
    next_sequence: 16201,
    asset_revision: 1,
    ready: false,
    error: stepError,
    renderer: 'geometry',
    coop: { code: 'private-room', player_count: 2, wingmen: 1 },
    ai: { tier: 'journeyman', wingmen: 1 },
  };
  const context = buildOriginalFeedbackContext(status, {
    level_id: 'level.magic_carpet_2.night_spire',
    phase: 'loading',
    error: 'Game request failed (503)',
  }, 'voxel', { pathname: '/mc2/', search: '?sid=private-session&token=private-token' });
  const report = formatFeedback({ author: '', category: 'Bug', title: 'Mission crash', description: '', context });
  assert.deepEqual(report.context, {
    source: 'original-browser',
    error: stepError,
    mission: 'level.magic_carpet_2.revealed_way',
    level_id: 'level.magic_carpet_2.revealed_way',
    mission_name: 'Revealed Way',
    phase: 'playing',
    tick: 16201,
    sequence: 16201,
    frame_tick: null,
    asset_revision: 1,
    ready: false,
    renderer: 'geometry',
    visual: 'living-world',
    voxel: true,
    coop: { player_count: 2, wingmen: 1, has_room_code: true },
    ai: status.ai,
    path: '/mc2/',
    session_id: true,
  });
});

test('uses retained telemetry and client error when the bridge omits those fields', () => {
  const context = buildOriginalFeedbackContext({ ready: false, level_id: null, error: null }, {
    level_id: 'level.magic_carpet_2.revealed_way',
    phase: 'paused',
    tick: 0n,
    asset_revision: 0,
    error: 'TypeError: failed to read /original-api/status?sid=private-session',
  }, 'indexed', { pathname: '/original.html', search: '' });
  assert.equal(context.error, 'TypeError: failed to read /original-api/status?sid=[redacted]');
  assert.equal(context.mission_name, 'Revealed Way');
  assert.equal(context.phase, 'paused');
  assert.equal(context.tick, '0');
  assert.equal(context.sequence, '0');
  assert.equal(context.asset_revision, 0);
  assert.equal(context.visual, 'classic');
  assert.equal(context.voxel, false);
  assert.equal(context.session_id, false);
  assert.equal(buildOriginalFeedbackContext(null, {}, 'repainted', { pathname: '/mc2/', search: '' }).mission_name, null);
});

test('captures up to eight recent browser errors without changing console output', () => {
  const page = new EventTarget();
  const logged: unknown[][] = [];
  const logger = { error: (...args: unknown[]) => logged.push(args) };
  const snapshot = installFeedbackErrorCapture(page, logger);
  for (let index = 0; index < 8; index++) logger.error(`error ${index}`);

  const error = new Error('Cannot render scene');
  page.dispatchEvent(Object.assign(new Event('error'), { error }));
  page.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason: 'x'.repeat(400) }));
  const url = 'https://user:password@example.test/mc2/?sid=private-session&token=secret#fragment';
  logger.error('Fetch failed:', url);

  assert.deepEqual(logged.at(-1), ['Fetch failed:', url]);
  const recent = snapshot();
  assert.equal(recent.length, 8);
  assert.equal(recent[0]?.message, 'error 3');
  assert.deepEqual(recent.slice(-3).map(({ source, message }) => [source, message]), [
    ['window.error', 'Error: Cannot render scene'],
    ['unhandledrejection', 'x'.repeat(300)],
    ['console.error', 'Fetch failed: https://example.test/mc2/?sid=[redacted]&token=[redacted]'],
  ]);
  for (const entry of recent) assert.equal(new Date(entry.timestamp).toISOString(), entry.timestamp);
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

test('sanitizes screenshot data URLs and attaches valid ones', () => {
  const jpeg = 'data:image/jpeg;base64,/9j/4AAQSkZJRg==';
  const png = 'data:image/png;base64,iVBORw0KGgo=';
  assert.equal(sanitizeScreenshotDataUrl(`  ${jpeg}  `), jpeg);
  assert.equal(sanitizeScreenshotDataUrl(png), png);
  assert.equal(sanitizeScreenshotDataUrl('data:image/svg+xml;base64,PHN2Zz4='), undefined);
  assert.equal(sanitizeScreenshotDataUrl('https://example.test/shot.jpg'), undefined);
  assert.equal(sanitizeScreenshotDataUrl('data:image/jpeg;base64,not valid!'), undefined);
  assert.equal(sanitizeScreenshotDataUrl(''), undefined);
  assert.equal(sanitizeScreenshotDataUrl(null), undefined);

  const withShot = formatFeedback({
    author: 'Alice',
    category: 'Visual / Art',
    title: 'Sky seam',
    description: 'Visible line on horizon',
    context: { tick: 7 },
    screenshot_data_url: jpeg,
  });
  assert.equal(withShot.screenshot_data_url, jpeg);

  const withInvalid = formatFeedback({
    author: 'Alice',
    category: 'Visual / Art',
    title: 'Sky seam',
    description: 'Visible line on horizon',
    context: { tick: 7 },
    screenshot_data_url: 'data:text/html;base64,PGgxPg==',
  });
  assert.equal('screenshot_data_url' in withInvalid, false);
});
