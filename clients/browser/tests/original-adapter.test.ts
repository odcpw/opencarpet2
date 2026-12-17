import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decodeOriginalFrame, ORIGINAL_PACKET_BYTES, OriginalSceneHistory, originalInput, markedSpellCycle, markedSpellHand, preferenceKeyCode, domCodeToPreferenceKey, mouseAxisDelta, FlightMouseAccumulator, PREFERENCE_KEY_SLOTS, DEFAULT_PREFERENCE_KEYS, sourceMenuKeys, sourceMapKey, sourceKeyChoices, sourceAudioShortcut, sourceDisplayShortcut, sourceViewportShortcut, mapGestureAdmitted, MapMouseChord } from '../src/original-adapter.ts';

test('source F5/F6 audio shortcuts consume only unmodified press edges', () => {
  for (const [code, expected] of [['F5', 'toggle_sound'], ['F6', 'toggle_music']] as const) {
    assert.equal(sourceAudioShortcut(code, false, false, false), expected);
    assert.equal(sourceAudioShortcut(code, true, false, false), null);
    assert.equal(sourceAudioShortcut(code, false, true, false), null);
    assert.equal(sourceAudioShortcut(code, true, true, false), null);
    assert.equal(sourceAudioShortcut(code, false, false, true), null);
  }
  assert.equal(sourceAudioShortcut('F7', false, false, false), null);
});

test('source F8 and Shift+F1..F7 display shortcuts follow PlayerInput.cpp edges', () => {
  assert.equal(sourceDisplayShortcut('F8', false, false, false), 'toggle_player_names');
  assert.equal(sourceDisplayShortcut('F8', true, false, false), null);
  assert.equal(sourceDisplayShortcut('F8', false, true, false), null);
  assert.equal(sourceDisplayShortcut('F8', false, false, true), null);
  for (const [code, expected] of [
    ['F1', 'toggle_reflections'], ['F2', 'toggle_sky'], ['F3', 'toggle_shadows'], ['F4', 'toggle_dynamic_lighting'],
    ['F5', 'toggle_icons_map'], ['F6', 'toggle_panel_transparency'], ['F7', 'toggle_flat_shading'],
  ] as const) {
    assert.equal(sourceDisplayShortcut(code, true, false, false), expected);
    assert.equal(sourceDisplayShortcut(code, false, false, false), null);
    assert.equal(sourceDisplayShortcut(code, true, true, false), null);
    assert.equal(sourceDisplayShortcut(code, true, false, true), null);
  }
});

test('source viewport shortcuts map +/- and brackets, and yield when rebound in preference keys', () => {
  for (const code of ['Equal', 'NumpadAdd', 'BracketLeft']) {
    assert.equal(sourceViewportShortcut(code, false, false, false), 'enlarge');
    assert.equal(sourceViewportShortcut(code, true, false, false), null);
    assert.equal(sourceViewportShortcut(code, false, true, false), null);
    assert.equal(sourceViewportShortcut(code, false, false, true), null);
  }
  for (const code of ['Minus', 'NumpadSubtract', 'BracketRight']) {
    assert.equal(sourceViewportShortcut(code, false, false, false), 'shrink');
    assert.equal(sourceViewportShortcut(code, true, false, false), null);
    assert.equal(sourceViewportShortcut(code, false, true, false), null);
    assert.equal(sourceViewportShortcut(code, false, false, true), null);
  }
  assert.equal(sourceViewportShortcut('KeyA', false, false, false), null);
  const rebound = ['Minus', 'Equal', 'ArrowLeft', 'ArrowRight'];
  assert.equal(sourceViewportShortcut('Minus', false, false, false, rebound), null, 'rebound Minus is not hijacked');
  assert.equal(sourceViewportShortcut('Equal', false, false, false, rebound), null, 'rebound Equal is not hijacked');
  assert.equal(sourceViewportShortcut('NumpadSubtract', false, false, false, rebound), 'shrink', 'numpad still shrinks');
  assert.equal(sourceViewportShortcut('NumpadAdd', false, false, false, rebound), 'enlarge', 'numpad still enlarges');
});

test('map binding translates every native preference key to a physical browser code and round-trips', () => {
  for (const letter of 'ABCDEFGHIJKLMNOQSTUVWXYZ') {
    const code = `Key${letter}`;
    assert.equal(preferenceKeyCode(letter), code);
    assert.equal(domCodeToPreferenceKey(code), letter);
  }
  const named = { Minus: 'Minus', Equals: 'Equal', Semicolon: 'Semicolon', Backslash: 'Backslash',
    Comma: 'Comma', Period: 'Period', Slash: 'Slash', UpArrow: 'ArrowUp', DownArrow: 'ArrowDown',
    LeftArrow: 'ArrowLeft', RightArrow: 'ArrowRight', Return: 'Enter', Space: 'Space',
    LeftControl: 'ControlLeft', RightControl: 'ControlRight', LeftShift: 'ShiftLeft',
    RightShift: 'ShiftRight', LeftAlt: 'AltLeft', RightAlt: 'AltRight' };
  for (const [key, code] of Object.entries(named)) {
    assert.equal(preferenceKeyCode(key), code);
    assert.equal(domCodeToPreferenceKey(code), key);
  }
  for (const invalid of [null, undefined, '', 'Tab', 'P', 'R', '__proto__']) assert.equal(preferenceKeyCode(invalid), null);
  for (const invalid of ['', 'Tab', 'Escape', 'KeyP', 'KeyR', 'Digit1', 'F1', '__proto__']) assert.equal(domCodeToPreferenceKey(invalid), null);
  assert.equal(PREFERENCE_KEY_SLOTS.length, 10);
  assert.equal(DEFAULT_PREFERENCE_KEYS.length, 10);
  for (const key of DEFAULT_PREFERENCE_KEYS) assert.equal(domCodeToPreferenceKey(preferenceKeyCode(key)!), key);
});

test('mouseAxisDelta scales by sensitivity (clamped 10..=400) and optionally inverts', () => {
  assert.ok(Math.abs(mouseAxisDelta(10, 100, false, 0.42) - 4.2) < 1e-9);
  assert.ok(Math.abs(mouseAxisDelta(10, 100, false, 0.34) - 3.4) < 1e-9);
  assert.ok(Math.abs(mouseAxisDelta(10, 100, true, 0.34) - -3.4) < 1e-9);
  assert.ok(Math.abs(mouseAxisDelta(10, 200, false, 0.42) - 8.4) < 1e-9);
  assert.ok(Math.abs(mouseAxisDelta(10, 50, true, 0.34) - -1.7) < 1e-9);
  assert.ok(Math.abs(mouseAxisDelta(10, 1, false, 0.42) - 0.42) < 1e-9, 'clamps sensitivity below 10');
  assert.ok(Math.abs(mouseAxisDelta(10, 999, false, 0.42) - 16.8) < 1e-9, 'clamps sensitivity above 400');
  assert.ok(Math.abs(mouseAxisDelta(10, Number.NaN, false, 0.42) - 4.2) < 1e-9, 'defaults non-finite sensitivity to 100');
  assert.equal(mouseAxisDelta(0, 100, true, 0.34), 0);
  assert.equal(mouseAxisDelta(Number.POSITIVE_INFINITY, 100, false, 0.42), 0);
});

test('FlightMouseAccumulator delivers immediate motion, preserves pending deltas, and decays cleanly on tick advance', () => {
  const acc = new FlightMouseAccumulator(0.2, 0.75, 64);
  assert.equal(acc.hasActiveOrPending(), false);
  assert.equal(acc.add(0, 0), false);
  assert.equal(acc.add(Number.NaN, 1), false);

  // Flick right: immediately visible via peek and clamped to [-64, 64]
  assert.equal(acc.add(15, -6), true);
  assert.deepEqual(acc.peek(), { x: 15, y: -6 });
  assert.equal(acc.hasActiveOrPending(), true);

  // Send starts at tick 100; new delta arriving while POST is in-flight stays pending
  assert.deepEqual(acc.beginSend(), { x: 15, y: -6 });
  assert.equal(acc.add(5, 0), true);
  assert.deepEqual(acc.peek(), { x: 20, y: -6 });

  // Stale tick while POST is in-flight must not consume active steering
  assert.equal(acc.onTickAdvanced(101n), false);
  acc.finishSend(101n, 1000);

  // Equal or older tick must not consume active steering
  assert.equal(acc.onTickAdvanced(101n), false);

  // Strictly newer tick decays ONLY the sent active portion (15 -> 3, -6 -> -1.2), preserving pending +5
  assert.equal(acc.onTickAdvanced(102n), true);
  const afterConsume = acc.peek();
  assert.ok(Math.abs(afterConsume.x - 8) < 1e-9, `expected 3 + 5 = 8, got ${afterConsume.x}`);
  assert.ok(Math.abs(afterConsume.y - -1.2) < 1e-9, `expected -1.2, got ${afterConsume.y}`);

  // Send again and stop moving: decays to exact 0 cleanly in 2 ticks instead of drifting
  acc.beginSend();
  acc.finishSend(102n, 1033);
  assert.equal(acc.onTickAdvanced(103n), true);
  assert.ok(Math.abs(acc.peek().x - 1.6) < 1e-9);
  assert.equal(acc.peek().y, 0, 'sub-threshold residual snaps directly to 0');

  acc.beginSend();
  acc.finishSend(103n, 1066);
  assert.equal(acc.onTickAdvanced(104n), true);
  assert.deepEqual(acc.peek(), { x: 0, y: 0 });

  // Fallback timer prevents stuck steering if frames pause
  acc.add(10, 0);
  acc.beginSend();
  acc.finishSend(104n, 2000);
  assert.equal(acc.onFallbackTimer(2030, 42), false);
  assert.equal(acc.onFallbackTimer(2042, 42), true);
  assert.ok(Math.abs(acc.peek().x - 2) < 1e-9);

  // Clamp and clear
  acc.add(500, -500);
  assert.deepEqual(acc.peek(), { x: 64, y: -64 });
  acc.clear();
  assert.deepEqual(acc.peek(), { x: 0, y: 0 });
  assert.equal(acc.hasActiveOrPending(), false);
});

test('source menu bindings and hardcoded left modifiers follow held and released keys', () => {
  const bindings = ['UpArrow', 'DownArrow', 'LeftArrow', 'RightArrow', 'B', 'J', 'K', 'L', 'M', 'N'].map(preferenceKeyCode);
  const read = (...codes: string[]) => sourceMenuKeys(new Set(codes), bindings);
  assert.deepEqual(read(), { spells: false, information: false, mark: false, next: false, previous: false });
  assert.equal(read('KeyJ').spells, true);
  assert.equal(read('ControlRight').spells, false);
  const right = new Set(['ControlRight']);
  assert.equal(sourceMenuKeys(right, []).spells, true);
  assert.equal(sourceMenuKeys(right, ['ControlRight']).spells, false);
  assert.equal(read('ControlLeft').spells, false, 'superseded spell binding is inactive');
  assert.equal(read('KeyK').information, true);
  assert.equal(read('KeyL').mark, true); assert.equal(read('KeyL').next, false);
  assert.equal(read('KeyM').next, true); assert.equal(read('KeyN').previous, true);
  assert.equal(read('KeyN').information, true, 'previous modifier also reveals map information');
  assert.equal(read('ShiftLeft').mark, true); assert.equal(read('ShiftLeft').next, true);
  assert.equal(read('AltLeft').previous, true); assert.equal(read('AltLeft').information, true);
  assert.equal(read('ShiftRight').mark, false); assert.equal(read('AltRight').previous, false);
  const held = new Set(['KeyK', 'KeyN']);
  held.delete('KeyK');
  assert.equal(sourceMenuKeys(held, bindings).information, true, 'previous remains held after info key release');
  held.delete('KeyN');
  assert.equal(sourceMenuKeys(held, bindings).information, false, 'last release hides information');
  held.add('KeyJ'); held.clear();
  assert.equal(sourceMenuKeys(held, bindings).spells, false, 'focus clear does not retain a menu modifier');
  assert.equal(sourceMapKey('Tab', 'Enter'), true);
  assert.equal(sourceMapKey('Tab', 'KeyB'), false);
  assert.equal(sourceMapKey('KeyB', 'KeyB'), true);
  assert.equal(sourceKeyChoices('LeftAlt', 'LeftAlt', 'LeftAlt'), 'LeftAlt');
  assert.equal(sourceKeyChoices('LeftAlt', 'K', 'N'), 'LeftAlt or K or N');
});

test('map chord uses a physical edge, consumes both buttons, and respects menu precedence', () => {
  const flight = { mapOpen: false, spellsOpen: false, controlHeld: false, cycleHeld: false };
  const chord = new MapMouseChord();
  assert.equal(chord.press(0, flight), false);
  assert.equal(chord.press(2, flight), true);
  assert.equal(chord.isConsumed(0), true); assert.equal(chord.isConsumed(2), true);
  assert.equal(chord.press(2, flight), false, 'held buttons do not toggle twice');
  chord.release(2); assert.equal(chord.isConsumed(2), false); assert.equal(chord.isConsumed(0), true);
  assert.equal(chord.press(2, { ...flight, mapOpen: true }), true, 'a fresh edge closes the map');
  chord.clear();
  assert.equal(chord.press(2, flight), false);
  assert.equal(chord.press(0, flight), true, 'right then left also opens the map');
  chord.clear();
  assert.equal(chord.press(0, { ...flight, controlHeld: true }), false);
  assert.equal(chord.press(2, { ...flight, controlHeld: true }), false, 'Ctrl wins in flight');
  assert.equal(mapGestureAdmitted({ ...flight, cycleHeld: true }), false, 'modified spell cycling wins in flight');
  assert.equal(mapGestureAdmitted({ ...flight, mapOpen: true, controlHeld: true }), true, 'map close precedes Ctrl');
  assert.equal(mapGestureAdmitted({ ...flight, mapOpen: true, cycleHeld: true }), true, 'map close precedes cycling');
  assert.equal(mapGestureAdmitted({ ...flight, mapOpen: true, spellsOpen: true }), false, 'open spell menu wins');
});

test('source marked-spell gestures choose the clicked hand and reverse modifier', () => {
  assert.deepEqual(markedSpellCycle(0, true, false), {hand: 'left', direction: 'next'});
  assert.deepEqual(markedSpellCycle(2, true, true), {hand: 'right', direction: 'previous'});
  assert.deepEqual(markedSpellCycle(0, false, true), {hand: 'left', direction: 'previous'});
  assert.equal(markedSpellCycle(0, false, false), null);
  assert.equal(markedSpellCycle(1, true, false), null);
  assert.equal(markedSpellHand(0, 'none'), 'left');
  assert.equal(markedSpellHand(0, 'left'), 'none');
  assert.equal(markedSpellHand(2, 'left'), 'right');
  assert.equal(markedSpellHand(2, 'right'), 'none');
});

function packet(revision = 1n, flags = 1, generation = 5n): Uint8Array {
  const bytes = new Uint8Array(ORIGINAL_PACKET_BYTES); const v = new DataView(bytes.buffer);
  v.setUint32(0, 0x3146434d, true); v.setUint16(4, 1, true); v.setUint16(6, 56, true);
  v.setUint16(8, 320, true); v.setUint16(10, 200, true); v.setUint32(12, flags, true);
  v.setBigUint64(16, generation, true); v.setBigUint64(24, 6n, true);
  v.setBigUint64(32, 9007199254740993n, true); v.setBigUint64(40, revision, true); v.setBigUint64(48, revision, true);
  bytes.fill(7, 56, 56 + 64000); bytes[56 + 64000] = 123;
  return bytes;
}

test('bounded versioned frame preserves u64 and owns copied pixels/palette, including offset views', () => {
  const source = packet(); const prefixed = new Uint8Array(source.length + 17); prefixed.set(source, 9);
  const frame = decodeOriginalFrame(prefixed.subarray(9, 9 + source.length));
  source.fill(0); prefixed.fill(0);
  assert.equal(frame.tick, 9007199254740993n); assert.equal(frame.indices.length, 64000);
  assert.equal(frame.indices[63999], 7); assert.equal(frame.palette[0], 123); assert.equal(frame.palette.length, 768);
});

test('reject truncated, oversized, wrong-version, wrong-dimension and incomplete source packets', () => {
  for (const size of [0, 55, ORIGINAL_PACKET_BYTES - 1, ORIGINAL_PACKET_BYTES + 1])
    assert.throws(() => decodeOriginalFrame(new Uint8Array(size)));
  for (const [offset, value] of [[0, 0], [4, 2], [6, 48], [8, 640], [10, 400], [12, 0], [12, 3], [12, 7], [12, 17]]) {
    const bytes = packet(); new DataView(bytes.buffer).setUint16(offset!, value!, true);
    assert.throws(() => decodeOriginalFrame(bytes));
  }
});

test('history blends current-high/prior-low once per revision and clears across generations', () => {
  const history = new OriginalSceneHistory(); const normal = new Uint8Array(65536), exit = new Uint8Array(65536);
  normal[(9 << 8) | 7] = 41; exit[(10 << 8) | 41] = 99;
  assert.equal(history.compose(decodeOriginalFrame(packet()))[0], 7);
  const next = packet(2n, 5); next[56] = 9;
  assert.equal(history.compose(decodeOriginalFrame(next), { normal, exit })[0], 41);
  assert.equal(history.compose(decodeOriginalFrame(next), { normal, exit })[0], 41, 'same revision never compounds history');
  const ending = packet(3n, 13); ending[56] = 10;
  assert.equal(history.compose(decodeOriginalFrame(ending), { normal, exit })[0], 99);
  assert.equal(history.compose(decodeOriginalFrame(packet(4n, 5, 12n)))[0], 7, 'load/reset must not retain old-scene ghosts');
  assert.throws(() => history.compose(decodeOriginalFrame(packet(5n, 5, 12n))), /history table/);
});

test('browser input is bounded native intent and clearing keys releases movement/fire', () => {
  const held = originalInput(new Set(['KeyW', 'KeyA', 'ArrowDown']), Infinity, 999, { selected: true });
  assert.equal(held.longitudinal, 'accelerate'); assert.equal(held.lateral, 'negative');
  assert.equal(held.roll_axis, 0); assert.equal(held.pitch_axis, 64); assert.equal(held.cast_selected, true);
  const clear = originalInput(new Set()); assert.equal(clear.longitudinal, 'coast');
  assert.equal(clear.lateral, 'neutral'); assert.equal(clear.cast_selected, false);
});

test('native keyboard slots drive flight independently of mouse steering and touch', () => {
  const bound = ['UpArrow', 'DownArrow', 'LeftArrow', 'RightArrow', 'Return'].map(preferenceKeyCode);
  const input = (held: string[], keys = bound) => originalInput(new Set(held), 0, 0, {}, keys);
  const arrows = input(['ArrowUp', 'ArrowRight']);
  assert.equal(arrows.longitudinal, 'accelerate'); assert.equal(arrows.lateral, 'positive');
  assert.equal(arrows.pitch_axis, 0); assert.equal(arrows.roll_axis, 0);
  assert.equal(input(['ArrowLeft', 'ArrowRight']).lateral, 'positive');
  assert.equal(input(['KeyW']).longitudinal, 'accelerate');
  const rebound = ['J', 'DownArrow', 'LeftArrow', 'W', 'Return'].map(preferenceKeyCode);
  assert.equal(input(['ArrowUp'], rebound).longitudinal, 'coast');
  assert.equal(input(['KeyJ'], rebound).longitudinal, 'accelerate');
  assert.equal(input(['KeyW'], rebound).longitudinal, 'coast');
  assert.equal(input(['KeyW'], rebound).lateral, 'positive');
  assert.equal(input(['TouchForward'], rebound).longitudinal, 'accelerate');
  assert.equal(input(['TouchTurnLeft'], rebound).roll_axis, -28);
});

test('split map is a distinct uncomposited producer and cannot masquerade as a sprite-complete flight scene', () => {
  const map = packet(1n, 0); new DataView(map.buffer).setUint32(0, 0x314d434d, true);
  assert.throws(() => decodeOriginalFrame(map));
  const frame = decodeOriginalFrame(map, 'map'); assert.equal(frame.kind, 'map');
  assert.throws(() => new OriginalSceneHistory().compose(frame), /Map frames/);
  const falseSprites = map.slice(); new DataView(falseSprites.buffer).setUint32(12, 1, true);
  assert.throws(() => decodeOriginalFrame(falseSprites, 'map'));
});
