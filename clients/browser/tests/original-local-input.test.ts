import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LocalFlightInput } from '../src/original-local-input.ts';

test('only a flight turn acknowledges movement, key edges survive intervening menu commands', () => {
  const pilot = new LocalFlightInput();
  pilot.submit({roll_axis: 19, cast_left: true}, 12, 0);
  pilot.queue({abandon_action: 'open_spell_menu'});
  pilot.submit({roll_axis: 24, cast_left: false}, 14, 21);
  assert.equal(pilot.turn(33).abandon_action, 'open_spell_menu');
  assert.equal(pilot.applied, null);
  const next = pilot.turn(66);
  assert.equal(next.cast_left, true);
  assert.equal(next.roll_axis, 24);
  assert.deepEqual(pilot.applied, ['wasm', 14]);
  assert.equal(pilot.turn(100).cast_left, false);
});

test('focus loss, pause and map changes release the same controls as the full browser host', () => {
  const pilot = new LocalFlightInput();
  pilot.submit({pitch_axis: 32, cast_right: true, cast_right_held: true, full_stop: true}, 1, 0);
  pilot.mapChanged();
  const turn = pilot.turn(10);
  assert.equal(turn.full_stop, true);
  assert.equal(turn.cast_right, false);
  assert.equal(turn.cast_right_held, undefined);
  pilot.queue({abandon_action:'close_spell_menu'});
  pilot.reset();
  assert.equal(pilot.turn(50).abandon_action, 'close_spell_menu');
  assert.equal(pilot.turn(90).pitch_axis, 0);
  assert.equal(pilot.applied, null);
  pilot.queue({abandon_action:'open_spell_menu'});
  pilot.reset(true);
  assert.equal(pilot.turn(100).abandon_action, undefined);
});

test('a missing release cannot leave a hand casting indefinitely', () => {
  const pilot = new LocalFlightInput();
  pilot.submit({cast_left_held:true}, 0, 0);
  assert.equal(pilot.turn(399).cast_left_held, true);
  assert.equal(pilot.turn(400).cast_left_held, undefined);
  pilot.submit({full_stop:true, cast_left_held:true}, 1, 420);
  assert.equal(pilot.turn(433).cast_left_held, undefined);
});

test('steering survives spell selection and only recenters on an explicit request', () => {
  const pilot = new LocalFlightInput();
  const aim = {pitch_axis: -90, roll_axis: 87, steering_observation: [1, 2]};
  pilot.submit({...aim, cast_left_held: true, longitudinal: 'accelerate'}, 1, 0);
  pilot.queue({abandon_action: 'open_spell_menu'});
  pilot.queue({assign_spell: {hand: 'left'}});
  pilot.queue({abandon_action: 'close_spell_menu'});
  for (const tick of [1, 2, 3]) {
    const turn = pilot.turn(tick * 33);
    assert.equal(turn.longitudinal, 'coast');
    assert.equal(turn.cast_left_held, undefined);
    assert.equal(turn.pitch_axis, -90);
    assert.equal(turn.roll_axis, 87);
    assert.deepEqual(turn.steering_observation, aim.steering_observation);
  }
  assert.equal(pilot.turn(5000).pitch_axis, -90);
  pilot.recenter();
  assert.equal(pilot.turn(5033).pitch_axis, 0);
  assert.equal(pilot.turn(5066).steering_observation, undefined);
  pilot.submit({...aim, full_stop: true}, 2, 5100);
  assert.equal(pilot.turn(5100).full_stop, true);
  assert.equal(pilot.turn(5133).roll_axis, 0);
  assert.equal(pilot.turn(5166).pitch_axis, 0);
});
