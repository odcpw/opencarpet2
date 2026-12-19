/// <reference types="vite/client" />
// Keep the worker in the preloaded flight module so it can start even on a
// connection saturated by the world download.
import MaterialWorker from './flight-materials.worker?worker&inline';
import type { BiomeId } from './atmosphere';
import type { landscapePixels } from './surface-field';
import type { buildingPixels } from './building-materials';

export interface FlightMaterials {
  buildings?: ReturnType<typeof buildingPixels>;
  landscape?: ReturnType<typeof landscapePixels>;
  clouds?: Uint8Array;
}

export interface MaterialJob {
  layer: keyof FlightMaterials;
  biome: BiomeId;
}

// Transfer the pixel buffers. WebGL and all THREE textures stay on the main
// thread. A blocked or failed worker falls back to the identical local baker.
function bake(job: MaterialJob): Promise<FlightMaterials> {
  return new Promise<FlightMaterials>(resolve => {
    const worker = new MaterialWorker();
    const finish = (result: FlightMaterials) => {
      clearTimeout(timeout);
      worker.terminate();
      resolve(result);
    };
    const timeout = setTimeout(() => finish({}), 5000);
    worker.onmessage = event => finish(event.data);
    worker.onmessageerror = () => finish({});
    worker.onerror = event => { event.preventDefault(); finish({}); };
    worker.postMessage(job);
  }).catch(() => ({}));
}

let pending: { biome: BiomeId; result: Promise<FlightMaterials | undefined> } | undefined;
export function primeFlightMaterials(biome: BiomeId): void {
  pending ??= { biome, result: prepareFlightMaterials(biome) };
}

export async function prepareFlightMaterials(biome: BiomeId): Promise<FlightMaterials | undefined> {
  const primed = pending;
  pending = undefined;
  if (primed?.biome === biome) return primed.result;
  if (typeof Worker === 'undefined' || navigator.hardwareConcurrency < 4) return;
  const jobs = [bake({layer: 'buildings', biome}), bake({layer: 'landscape', biome})];
  if (biome !== 'cave') jobs.push(bake({layer: 'clouds', biome}));
  return Object.assign({}, ...await Promise.all(jobs));
}
