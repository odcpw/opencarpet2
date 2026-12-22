import { compileFlightInput } from '../build-flight.mjs';
import { FlightInput } from '../src/flight-input.ts';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decodeOriginalFrame, ORIGINAL_PACKET_BYTES, OriginalSceneHistory, originalInput, markedSpellCycle, markedSpellHand, preferenceKeyCode, domCodeToPreferenceKey, PREFERENCE_KEY_SLOTS, DEFAULT_PREFERENCE_KEYS, sourceMenuKeys, sourceMapKey, sourceKeyChoices, sourceAudioShortcut, sourceDisplayShortcut, sourceViewportShortcut, mapGestureAdmitted, MapMouseChord } from '../src/original-adapter.ts';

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

const module = new WebAssembly.Module(compileFlightInput());

test('controller edges, neutral transitions and held pitch use native sampling', () => {
  const pad = new FlightInput(module);
  assert.deepEqual(pad.triggers(1,0), {held:1,pressed:1});
  for (let i=0; i<60; i++) assert.deepEqual(pad.triggers(1,0), {held:1,pressed:0});
  assert.deepEqual(pad.triggers(1,1), {held:3,pressed:2});
  assert.deepEqual(pad.triggers(0,0), {held:0,pressed:0});
  pad.motion(40,60,100,false);
  assert.equal(pad.sticks([0,0,.1,.1],false),undefined);
  assert.equal(pad.sample(false,false).roll,16);
  assert.deepEqual(pad.sticks([0,-1,0,1],false),{roll:0,pitch:-127,throttle:127,strafe:0});
  assert.equal(pad.sticks([0,-1,0,1],true)?.pitch,127);
  assert.equal(pad.sticks([0,0,.22,0],false,25),undefined);
  assert.equal(pad.sticks([0,0,.49,0],false,15,true),undefined);
  assert.equal(pad.sticks([0,0,.51,0],false,15,true)?.roll,127);
  assert.equal(pad.sticks([],false),undefined);
  assert.equal(pad.sample(false,false).roll,0);
});

test('one physical movement holds the desktop steering position across flight and catch-up turns', () => {
  const mouse = new FlightInput(module);
  const keys = new Set(['KeyW']);
  const axes = (low: boolean, invert = false) => {
    const { roll, pitch } = mouse.sample(invert, low);
    const command = originalInput(keys, roll, pitch);
    return [command.roll_axis, command.pitch_axis];
  };
  assert.equal(mouse.motion(80, 50, 100, false), true);
  for (let tick = 0; tick < 90; tick++) assert.deepEqual(axes(false), [32, -26]);
  assert.deepEqual(axes(true), [32, -32]);
  assert.deepEqual(axes(true, true), [32, 32]);
  mouse.motion(-80, -50, 100, false);
  assert.deepEqual(axes(false), [0, 0]);
  mouse.motion(500, -500, 400, false);
  assert.deepEqual(axes(false), [127, 127]);
  mouse.motion(-1000, 1000, 400, false);
  assert.deepEqual(axes(false), [-127, -126]); // final two source pixels are reserved
  mouse.clear();
  assert.deepEqual(mouse.sample(false, false), {roll: 0, pitch: 0, observation: [0, 0]});
});

test('sub-pixel samples move the assistance pointer even before a command changes', () => {
  const mouse = new FlightInput(module);
  assert.equal(mouse.motion(NaN, 1, 100, true), false);
  mouse.motion(1, 1, 50, true);
  const first = mouse.sample(false, true);
  assert.deepEqual([first.roll, first.pitch], [0, 0]);
  mouse.motion(1, 1, 50, true);
  const second = mouse.sample(false, true);
  assert.deepEqual([second.roll, second.pitch], [0, 0]);
  assert.notDeepEqual(first.observation, second.observation);
  const bits = new Uint32Array(new Float32Array([Math.fround(128 / 32000) * 100,
    -Math.fround(128 / 20000) * 100]).buffer);
  assert.deepEqual(second.observation, Array.from(bits));
  mouse.motion(1, 1, 200, true);
  const third = mouse.sample(false, true);
  assert.deepEqual([third.roll, third.pitch], [1, -1]);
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
  assert.equal(held.roll_axis, 0); assert.equal(held.pitch_axis, 127); assert.equal(held.cast_selected, true);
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
