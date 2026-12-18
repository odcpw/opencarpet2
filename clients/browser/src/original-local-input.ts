// Mirror the browser host's input mailbox. Steering describes the latest physical
// state. A press survives until a flight turn consumes it, even if a menu
// command or another input packet arrives first.
type Command = Record<string, unknown>;
const neutral = { longitudinal: 'coast', lateral: 'neutral', roll_axis: 0, pitch_axis: 0,
  cast_selected: false, cast_left: false, cast_right: false };
const edges = ['cast_selected', 'cast_left', 'cast_right', 'recover_player', 'full_stop', 'surrender_player', 'remove_castle_stage'];

export class LocalFlightInput {
  private input: Command = { ...neutral };
  private sequence: number | undefined;
  private heldUntil = 0;
  private readonly controls: Command[] = [];
  applied: ['wasm', number] | null = null;

  reset(dropControls = false): void {
    this.input = { ...neutral };
    this.sequence = undefined;
    this.applied = null;
    this.heldUntil = 0;
    if (dropControls) this.controls.length = 0;
  }

  submit(command: Command, sequence: number, now: number): void {
    const next: Command = { ...neutral, ...command };
    for (const key of edges) if (this.input[key]) next[key] = true;
    this.input = next;
    this.sequence = sequence;
    this.heldUntil = now + 400;
  }

  queue(fields: Command): void {
    if (this.controls.length >= 128) throw new Error('Too many pending turn controls');
    this.controls.push({ ...fields });
  }

  recenter(): void {
    this.input.roll_axis = this.input.pitch_axis = 0;
    delete this.input.steering_observation;
  }

  mapChanged(): void {
    this.input.cast_left = this.input.cast_right = this.input.cast_selected = false;
    this.heldUntil = 0;
  }

  turn(now: number): Command {
    const control = this.controls.shift();
    if (control) {
      // Menu turns keep the steering position without consuming button edges.
      const { roll_axis, pitch_axis, steering_observation } = this.input;
      return { ...neutral, roll_axis, pitch_axis, steering_observation, ...control };
    }
    this.applied = this.sequence === undefined ? null : ['wasm', this.sequence];
    const command = { ...this.input };
    for (const key of edges) if (this.input[key]) this.input[key] = false;
    if (command.full_stop) this.recenter();
    if (command.full_stop || now >= this.heldUntil) {
      delete command.cast_left_held;
      delete command.cast_right_held;
    }
    return command;
  }
}
