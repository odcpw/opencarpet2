import { buildingPixels } from './building-materials';
import { cloudPixels } from './cloud-volume';
import type { MaterialJob } from './flight-materials';
import { landscapePixels } from './surface-field';

self.onmessage = ({ data: { layer, biome } }: MessageEvent<MaterialJob>) => {
  if (layer === 'buildings') {
    const buildings = buildingPixels(biome);
    self.postMessage({ buildings }, { transfer: [buildings.paint.buffer, buildings.relief.buffer] });
  } else if (layer === 'landscape') {
    const landscape = landscapePixels(biome, true);
    self.postMessage({ landscape }, { transfer: [landscape.packed.buffer, landscape.relief.strata.buffer] });
  } else {
    const pixels = cloudPixels();
    self.postMessage({ [layer]: pixels }, { transfer: [pixels.buffer] });
  }
};
