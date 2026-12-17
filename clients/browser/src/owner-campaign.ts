import type { MissionInputs } from './original-wasi';
import { ownerSpeech } from './owner-speech';

const discSize = 3063856;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
type Catalog = {
  inputs: MissionInputs; records: Record<string, [number, number]>; bindings: number[];
  art: { missions: {level_id: string}[] };
};
export type OwnerFiles = { catalog: Catalog; key: CryptoKey; levels: ArrayBuffer; speech?: Blob[] };

async function readDisc(file: File): Promise<ArrayBuffer> {
  // The English GOG MODE1/2352 image has 2048 data bytes per sector.
  // Read only the data track extents needed for LEVELS.DAT.
  const stride = 2352, offset = 16;
  const extent = async (sector: number, length: number) => {
    if (length > 4 * 1024 * 1024 || sector * stride >= file.size) throw new Error('Bad disc extent');
    const first = sector * stride;
    const data = new Uint8Array(await file.slice(first, first + Math.ceil(length / 2048) * stride).arrayBuffer());
    const result = new Uint8Array(length);
    for (let at = 0, i = offset; at < length; at += 2048, i += stride)
      result.set(data.subarray(i, i + Math.min(length - at, 2048)), at);
    return result;
  };
  const pvd = await extent(16, 2048);
  if (decoder.decode(pvd.subarray(1, 6)) !== 'CD001') throw new Error('Unsupported CD image');
  const entry = (data: Uint8Array, at: number) => {
    const view = new DataView(data.buffer, data.byteOffset + at);
    return extent(view.getUint32(2, true), view.getUint32(10, true));
  };
  let directory = await entry(pvd, 156);
  for (const wanted of ['LEVELS', 'LEVELS.DAT']) {
    let found = false;
    for (let i = 0; i < directory.length;) {
      const size = directory[i]!;
      if (!size) { i += 2048 - i % 2048; continue; }
      const name = decoder.decode(directory.subarray(i + 33, i + 33 + directory[i + 32]!)).split(';')[0];
      if (name === wanted) { directory = await entry(directory, i); found = true; break; }
      i += size;
    }
    if (!found) throw new Error('Missing ' + wanted);
  }
  return directory.buffer;
}

async function product(key: CryptoKey, name: string, get: (url: string) => Promise<Response> = fetch) {
  const res = await get('/play/owner/' + name);
  if (!res.ok) throw new Error('Browser installation data unavailable');
  const bytes = await res.arrayBuffer();
  return crypto.subtle.decrypt({ name: 'AES-GCM', iv: bytes.slice(0, 12), additionalData: encoder.encode(name) },
    key, bytes.slice(12));
}

export async function selectOwner(files: File[]): Promise<OwnerFiles> {
  const data = files.find(item => item.name.toUpperCase() === 'LEVELS.DAT' && item.size === discSize);
  const image = files.find(item => item.name.toLowerCase() === 'mc2.dat');
  if (!data && !image) throw new Error('Choose the Magic Carpet II folder containing LEVELS.DAT or MC2.dat.');
  const levels = data ? await data.arrayBuffer() : await readDisc(image!);
  const digest = await crypto.subtle.digest('SHA-256', levels);
  const key = await crypto.subtle.importKey('raw', digest, 'AES-GCM', false, ['decrypt']);
  const catalog = JSON.parse(decoder.decode(await product(key, 'catalog'))) as Catalog;
  return { key, catalog, levels, speech: await ownerSpeech(files, image) };
}

function ownerDialog(title: string, content: string): HTMLDialogElement {
  const panel = document.createElement('dialog');
  panel.style.cssText = 'max-width:min(29rem,88vw);margin:auto;padding:2rem;color:#f2e4c7;background:#141c1b;border:1px solid #b99a61;line-height:1.6';
  panel.setAttribute('aria-label', title);
  panel.innerHTML = '<h2>' + title + '</h2>' + content;
  document.body.append(panel);
  panel.showModal();
  return panel;
}

export function ownerMultiplayer(): Promise<void> {
  const panel = ownerDialog('Play with friends', `
    <p>To host the full game, open the desktop launcher and choose <strong>Host friends</strong>.
    Only the host needs the game files.</p>
    <p>To join, open the private invite link from your host in a browser.</p>
    <form method="dialog"><button>Back to game</button>
    <a href="/#friends" target="_blank" rel="noopener" style="color:#eac384">Hosting guide ↗</a></form>`);
  return new Promise(resolve => {
    panel.onclose = () => { panel.remove(); resolve(); };
  });
}

export function chooseOwner(): Promise<OwnerFiles> {
  const panel = ownerDialog('Play your copy', '<p>Choose your English Magic Carpet II installation or CD folder. Your files stay on this device.</p><input type="file" webkitdirectory hidden><button>Choose game folder</button> <a href="./" style="color:#eac384">Play the demo</a><p role="status"></p>');
  panel.addEventListener('cancel', () => location.assign('/'));
  return new Promise(resolve => {
    const input = panel.querySelector('input')!, button = panel.querySelector('button')!;
    const status = panel.querySelector<HTMLElement>('[role="status"]')!;
    button.onclick = () => input.click();
    input.onchange = async () => {
      button.disabled = true;
      status.textContent = 'Checking the local game files…';
      try {
        const owner = await selectOwner(Array.from(input.files ?? []));
        panel.close(); panel.remove(); resolve(owner);
      } catch {
        status.textContent = 'Could not read this edition. Choose the original English folder containing LEVELS.DAT or MC2.dat.';
        input.value = ''; button.disabled = false;
      }
    };
  });
}

export async function inflate(response: Response) {
  if (!response.body) throw new Error('Empty installation data');
  return new Response(response.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
}

export async function installedFiles(owner: OwnerFiles, get?: (url: string) => Promise<Response>): Promise<ArrayBuffer> {
  const files = await inflate(new Response(await product(owner.key, 'bootstrap', get)));
  const parts: ArrayBuffer[] = [files];
  for (const [name, [start, length]] of Object.entries(owner.catalog.records)) {
    if (start < 0 || start + length > owner.levels.byteLength) throw new Error('Incomplete level record');
    const path = encoder.encode(name);
    const header = new DataView(new ArrayBuffer(6));
    header.setUint16(0, path.length, true); header.setUint32(2, length, true);
    parts.push(header.buffer, path.buffer, owner.levels.slice(start, start + length));
  }
  return new Blob(parts).arrayBuffer();
}

export function entries(bytes: ArrayBuffer) {
  const view = new DataView(bytes);
  const files = new Map<string, ArrayBuffer>();
  let at = 0;
  while (at < bytes.byteLength) {
    const length = view.getUint16(at, true), size = view.getUint32(at + 2, true);
    at += 6;
    if (!length || at + length + size > bytes.byteLength) throw new Error('Incomplete installation data');
    const name = decoder.decode(new Uint8Array(bytes, at, length));
    at += length;
    files.set(name, bytes.slice(at, at + size));
    at += size;
  }
  return files;
}

export async function missionChanges(owner: OwnerFiles, index: number, get?: (url: string) => Promise<Response>) {
  return inflate(new Response(await product(owner.key, String(index), get)));
}
