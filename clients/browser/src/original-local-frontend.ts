import type { MissionInputs, OriginalWasi } from './original-wasi';
import type { LocalReply } from './original-local-runtime';
import type { NativeFrontendReply } from './native-frontend';

// The desktop presenter takes null-terminated UTF-8 and a borrowed runtime
// handle. Transfer the resulting pixels directly, without the network codec.
const encoder = new TextEncoder();
const pixels = 640 * 480;
const rgbaBytes = pixels * 4;

export class LocalFrontend {
  private audioRemainder = 0;

  constructor(private core: OriginalWasi, inputs: MissionInputs) {
    const config = encoder.encode(JSON.stringify({
      generated: '/', menu: '/menu', profile: '/profile', media: '/media', packages: inputs.packages, levels: inputs.levels,
    }) + '\0');
    const at = core.scratch(config.length);
    core.bytes(at, config.length).set(config);
    core.call('mc_browser_frontend_open', at);
  }

  frame(handle: bigint, events: unknown[], elapsed: number) {
    const core = this.core;
    const json = encoder.encode(JSON.stringify(events) + '\0');
    const samples = elapsed * 44100 + this.audioRemainder;
    this.audioRemainder = samples % 1000000;
    const count = Math.floor(samples / 1000000) * 2;
    const size = rgbaBytes + count * 2;
    const at = core.scratch(8 + size + json.length);
    const out = at + 8;
    core.view().setBigUint64(at, handle, true);
    core.bytes(out + size, json.length).set(json);
    const command = core.status('mc_browser_frontend_frame', [at, out + size, BigInt(elapsed), out, pixels]);
    if (command < 0) throw new Error('Could not draw the campaign menu.');
    const sound = count > 0 && core.status('mc_browser_frontend_audio', [out + rgbaBytes, count]);
    const setup = core.status('mc_browser_frontend_joystick_setup', []);
    return { handle: core.view().getBigUint64(at, true), command, setup,
      body: core.bytes(out, sound ? size : rgbaBytes).slice().buffer };
  }
}

export const frontendReply = (body: ArrayBuffer, status: NativeFrontendReply): LocalReply => ({
  headers: { 'X-Frontend': JSON.stringify(status) }, body,
});

export async function readFrontend(response: Response): Promise<NativeFrontendReply> {
  if (!response.ok) throw new Error((await response.json()).error);
  const status = JSON.parse(response.headers.get('X-Frontend')!) as NativeFrontendReply;
  const buffer = await response.arrayBuffer();
  const rgba = new Uint8ClampedArray(buffer, 0, rgbaBytes);
  const sound = buffer.byteLength > rgbaBytes ? new Uint8Array(buffer, rgbaBytes) : undefined;
  return { ...status, frontend: { x: 0, y: 0, rgba, sound } };
}
