/// <reference lib="webworker" />

import { OriginalLocalRuntime, type LocalReply } from './original-local-runtime';
import { OriginalWasi, type MissionInputs } from './original-wasi';
import { installedFiles, type OwnerFiles } from './owner-campaign';
import { CampaignDownloads, wasmPath, type DownloadPlan } from './campaign-downloads';
type Request = { id: number; path: string; body?: string; base?: string; owner?: OwnerFiles; plan?: DownloadPlan; living?: boolean };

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

let downloads: CampaignDownloads | undefined;

async function open(base?: string, filesFromDisc?: OwnerFiles): Promise<OriginalLocalRuntime> {
  if (typeof WebAssembly !== 'object' || typeof WebAssembly.compileStreaming !== 'function')
    throw new Error('WebAssembly is unavailable. Allow WebAssembly in this browser or use the desktop player.');
  if (base && (typeof DecompressionStream !== 'function' || typeof TransformStream !== 'function'))
    throw new Error('This browser cannot unpack the campaign. Update your browser or use the desktop player.');
  const root = base ?? '/original-api/';
  const get = downloads ? downloads.fetch.bind(downloads) : checked;
  const read = <T>(path: string, consume: (response: Response) => Promise<T>) =>
    downloads ? downloads.read(path, consume) : checked(path).then(consume);
  const unpack = (response: Response) => decompress(response).arrayBuffer();
  const menuFile = base ? read(root + 'menu.gz', unpack) : undefined;
  const bootstrap = Promise.all([
    filesFromDisc ? filesFromDisc.catalog.inputs : read(root + 'mission.json', response => response.json() as Promise<MissionInputs>),
    filesFromDisc ? installedFiles(filesFromDisc, get) : read(root + 'mission-files.gz', unpack),
    // The previous cached module cannot write audio preferences under WASI.
    base ? read(wasmPath, response => WebAssembly.compileStreaming(decompress(response)))
      : get(root + 'sim_capi.wasm').then(response => WebAssembly.compileStreaming(response)),
    base ? new Map<number, number>() : textures(root),
    menuFile,
  ]);
  // Once the menu has arrived, use the rest of compilation and the time
  // spent in the frontend to warm the first island. A portal retries failures.
  void menuFile?.then(() => downloads?.warm()).catch(() => {});
  const [inputs, files, module, atlas, menu] = await bootstrap;
  const core = await OriginalWasi.open(module, files);
  if (menu) core.mountMenu(menu, filesFromDisc?.catalog.art);
  return new OriginalLocalRuntime(core, inputs, atlas, !!filesFromDisc?.speech);
}

const scope = self as unknown as DedicatedWorkerGlobalScope;
let runtime: Promise<OriginalLocalRuntime> | undefined;
let tail = Promise.resolve();
let owner: OwnerFiles | undefined;
scope.onmessage = ({ data }: MessageEvent<Request>) => {
  owner ??= data.owner;
  if (!runtime && data.base && data.plan)
    downloads = new CampaignDownloads(data.plan, owner, progress => scope.postMessage({ progress }));
  runtime ??= open(data.base, owner);
  tail = tail.then(async () => {
    const engine = await runtime!;
    if (data.base && data.path === '/control' && data.body)
      await engine.prepare(data.body, async index => {
        const adapt = owner && index > 5 ? owner : undefined;
        const shared = adapt ? adapt.catalog.bindings[index - 1]! : index;
        if (!downloads) throw new Error('Missing campaign download plan');
        const level = await downloads.level(index, shared, !!data.living);
        scope.postMessage({ art: { mission: index, files: level.files } },
          level.files.map(([, bytes]) => bytes));
        return [level.bytes, level.textures, shared, level.changes];
      });
    return engine.request(data.path, data.body);
  }).catch((error: unknown): LocalReply => ({
    status: 500, body: JSON.stringify({ error: error instanceof Error ? error.message : String(error) }),
    headers: { 'Content-Type': 'application/json' },
  })).then(reply => {
    scope.postMessage({ id: data.id, ...reply }, reply.body instanceof ArrayBuffer ? [reply.body] : []);
  });
};
