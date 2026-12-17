/// <reference lib="webworker" />

import { OriginalLocalRuntime, type LocalReply } from './original-local-runtime';
import { OriginalWasi, type MissionInputs } from './original-wasi';
import { installedFiles, missionChanges, type OwnerFiles } from './owner-campaign';
type Request = { id: number; path: string; body?: string; base?: string; owner?: OwnerFiles };

async function checked(path: string, priority: RequestPriority = 'auto'): Promise<Response> {
  const response = await fetch(path, {priority});
  if (!response.ok) throw new Error(`Unable to load ${path} (${response.status})`);
  return response;
}

function decompress(response: Response) {
  if (!response.body) throw new Error('Missing compressed game data');
  return new Response(response.body.pipeThrough(new DecompressionStream('gzip')),
    { headers: { 'Content-Type': 'application/wasm' } });
}

async function textures(base: string) {
  const atlas: {tmaps: {selector: number; width: number; height: number}[]} =
    await (await checked(base + 'world-assets/manifest')).json();
  return new Map(atlas.tmaps.map(row => [row.selector, row.width * row.height]));
}

// Fetch only the first environment during the intro. Keep simulation creation
// and level admission behind the user's selection on the engine's map.
function environment(base: string) {
  return Promise.all([
    checked(base + 'environment.gz', 'low').then(response => decompress(response).arrayBuffer()),
    textures(base),
  ]);
}
let first: ReturnType<typeof environment> | undefined;

async function open(base?: string, filesFromDisc?: OwnerFiles): Promise<OriginalLocalRuntime> {
  const root = base ?? '/original-api/';
  const bootstrap = Promise.all([
    filesFromDisc ? filesFromDisc.catalog.inputs : checked(root + 'mission.json').then(response => response.json() as Promise<MissionInputs>),
    filesFromDisc ? installedFiles(filesFromDisc) : checked(root + 'mission-files.gz').then(response => decompress(response).arrayBuffer()),
    base ? checked('/play/campaign.wasm.gz').then(response => WebAssembly.compileStreaming(decompress(response)))
      : checked(root + 'sim_capi.wasm').then(response => WebAssembly.compileStreaming(response)),
    base ? new Map<number, number>() : textures(root),
    base ? checked(root + 'menu.gz').then(response => decompress(response).arrayBuffer()) : undefined,
  ]);
  if (base) {
    first = environment(base + '1/');
    void first.catch(() => { first = undefined; });
  }
  const [inputs, files, module, atlas, menu] = await bootstrap;
  const core = await OriginalWasi.open(module, files);
  if (menu) core.mountMenu(menu, filesFromDisc?.catalog.art);
  return new OriginalLocalRuntime(core, inputs, atlas);
}

const scope = self as unknown as DedicatedWorkerGlobalScope;
let runtime: Promise<OriginalLocalRuntime> | undefined;
let tail = Promise.resolve();
let owner: OwnerFiles | undefined;
scope.onmessage = ({ data }: MessageEvent<Request>) => {
  owner ??= data.owner;
  runtime ??= open(data.base, owner);
  tail = tail.then(async () => {
    const engine = await runtime!;
    if (data.base && data.path === '/control' && data.body)
      await engine.prepare(data.body, index => {
        const adapt = owner && index > 5 ? owner : undefined;
        const shared = adapt ? adapt.catalog.bindings[index - 1]! : index;
        const base = data.base + String(shared) + '/';
        const ready = index === 1 && first ? first : environment(base);
        first = undefined;
        const delta = adapt ? missionChanges(adapt, index) : undefined;
        return Promise.all([ready, delta]).then(([[bytes, atlas], changes]) => [bytes, atlas, shared, changes]);
      });
    return engine.request(data.path, data.body);
  }).catch((error: unknown): LocalReply => ({
    status: 500, body: JSON.stringify({ error: error instanceof Error ? error.message : String(error) }),
    headers: { 'Content-Type': 'application/json' },
  })).then(reply => {
    scope.postMessage({ id: data.id, ...reply }, reply.body instanceof ArrayBuffer ? [reply.body] : []);
  });
};
