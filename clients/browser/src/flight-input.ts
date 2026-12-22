// The module is built from sim-input at bundle time. Each player owns its
// pointer state. The network transports only the sampled commands.
type FlightApi = {
  clear(): void;
  motion(x: number, y: number, sensitivity: number, low: boolean): number;
  axes(invert: boolean, low: boolean): number;
  observation(invert: boolean, low: boolean, vertical: boolean): number;
  sticks(x: number, y: number, u: number, v: number, invert: boolean, deadZone: number, digital: boolean): number;
  triggers(left: number, right: number, previous: number): number;
};

export class FlightInput {
  private readonly api: FlightApi;
  private buttons = 0;
  private stickActive = false;

  constructor(module: WebAssembly.Module) {
    this.api = new WebAssembly.Instance(module).exports as FlightApi;
  }

  clear(): void { this.api.clear(); }

  motion(dx: number, dy: number, sensitivity: number, low: boolean): boolean {
    return !!this.api.motion(dx, dy, Number.isFinite(sensitivity) ? sensitivity : 100, low);
  }

  sample(invert: boolean, low: boolean) {
    const axes = this.api.axes(invert, low);
    return { roll: axes << 24 >> 24, pitch: axes << 16 >> 24,
      observation: [this.api.observation(invert, low, false) >>> 0, this.api.observation(invert, low, true) >>> 0] };
  }

  sticks(axes: readonly number[], invert: boolean, deadZone = 15, digital = false) {
    const bits = this.api.sticks(axes[0] ?? 0, axes[1] ?? 0, axes[2] ?? 0, axes[3] ?? 0, invert, deadZone, digital);
    if (!!bits !== this.stickActive) this.clear();
    this.stickActive = !!bits;
    return bits ? {roll: bits << 24 >> 24, pitch: bits << 16 >> 24,
      strafe: bits << 8 >> 24, throttle: bits >> 24} : undefined;
  }

  triggers(left: number, right: number) {
    this.buttons = this.api.triggers(left, right, this.buttons);
    return { held: this.buttons & 3, pressed: this.buttons >> 2 };
  }
}
