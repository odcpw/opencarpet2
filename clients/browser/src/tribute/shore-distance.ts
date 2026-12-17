/** An RG8 byte step is one eighth of a source tile. */
export const SHORE_DISTANCE_STEPS_PER_TILE = 8;
const MAX_DISTANCE = 255;

/**
 * Build a toroidal distance texture from a tile mask (0 = land, nonzero = water).
 * R is distance into water, G is distance into land. The signed distance in
 * tiles is (r - g) * 255 / SHORE_DISTANCE_STEPS_PER_TILE for normalized samples.
 * Texels represent tile centers, so adjacent opposite texels are +/− half a
 * tile from the edge. Repeat wrapping and linear filtering interpolate across it.
 */
export function shoreDistances(
  mask: Uint8Array, width: number, height: number, output = new Uint8Array(mask.length * 2),
): Uint8Array {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1 ||
      mask.length !== width * height || output.length !== mask.length * 2) {
    throw new Error('Invalid shore mask extent');
  }
  const firstIsWater = mask[0] !== 0;
  if (!mask.some(value => (value !== 0) !== firstIsWater)) {
    const channel = firstIsWater ? 0 : 1;
    output.fill(0);
    for (let i = channel; i < output.length; i += 2) output[i] = MAX_DISTANCE;
    return output;
  }

  const axis = Math.max(width, height);
  const line = new Float64Array(axis);
  const distances = new Float64Array(mask.length);
  const sites = new Int32Array(axis * 3);
  const costs = new Float64Array(axis * 3);
  const breaks = new Float64Array(axis * 3);

  // The lower envelope of squared-distance parabolas gives a linear-time
  // Euclidean transform. Two neighboring copies supply sites across either seam.
  function transform(size: number, outputLine: Float64Array, offset: number, stride: number): void {
    let end = -1;
    for (let copy = -1; copy <= 1; copy++) {
      for (let i = 0; i < size; i++) {
        const cost = line[i]!;
        if (cost === Infinity) continue;
        const site = i + copy * size;
        let start = -Infinity;
        while (end >= 0) {
          const prev = sites[end]!;
          start = (cost - costs[end]!) / (2 * (site - prev)) + (site + prev) * 0.5;
          if (start > breaks[end]!) break;
          end--;
        }
        sites[++end] = site;
        costs[end] = cost;
        breaks[end] = end === 0 ? -Infinity : start;
      }
    }

    let active = 0;
    for (let i = 0; i < size; i++) {
      while (active < end && breaks[active + 1]! < i) active++;
      const site = sites[active]!;
      outputLine[offset + i * stride] = end < 0 ? Infinity : (i - site) ** 2 + costs[active]!;
    }
  }

  const column = new Float64Array(height);
  for (const water of [true, false]) {
    const channel = water ? 0 : 1;
    for (let z = 0; z < height; z++) {
      const row = z * width;
      for (let x = 0; x < width; x++) line[x] = (mask[row + x] !== 0) === water ? Infinity : 0;
      transform(width, distances, row, 1);
    }
    for (let x = 0; x < width; x++) {
      for (let z = 0; z < height; z++) line[z] = distances[z * width + x]!;
      transform(height, column, 0, 1);
      for (let z = 0; z < height; z++) {
        const i = z * width + x;
        output[i * 2 + channel] = (mask[i] !== 0) === water
          ? Math.min(MAX_DISTANCE, Math.round((Math.sqrt(column[z]!) - 0.5) * SHORE_DISTANCE_STEPS_PER_TILE))
          : 0;
      }
    }
  }
  return output;
}
