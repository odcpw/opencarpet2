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
  return shoreUpdater(width, height, output)(mask);
}

// Retain the row transform between revisions. A changed row can only
// influence columns where the nearest horizontal distance changed.
export function shoreUpdater(width: number, height: number, output: Uint8Array) {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1 ||
      output.length !== width * height * 2) {
    throw new Error('Invalid shore mask extent');
  }
  const previous = new Uint8Array(width * height);
  const rows = new Uint8Array(height);
  const columns = new Uint8Array(width);
  // At 33 tiles the encoded distance is saturated, even on axis.
  const radius = Math.ceil(MAX_DISTANCE / SHORE_DISTANCE_STEPS_PER_TILE + .5);
  const horizontal = [new Uint16Array(previous.length), new Uint16Array(previous.length)];
  let first = true;
  const axis = Math.max(width, height);
  const line = new Float64Array(axis);
  const row = new Float64Array(width);
  const sites = new Int32Array(axis * 3);
  const costs = new Float64Array(axis * 3);
  const breaks = new Float64Array(axis * 3);

  // The lower envelope of squared-distance parabolas gives a linear-time
  // Euclidean transform. Two neighboring copies supply sites across either seam.
  function transform(size: number, outputLine: Float64Array): void {
    let end = -1;
    for (let copy = -1; copy <= 1; copy++) {
      const from = copy === -1 ? Math.max(0, size - radius) : 0;
      const to = copy === 1 ? Math.min(size, radius) : size;
      for (let i = from; i < to; i++) {
        const cost = line[i]!;
        if (cost >= radius * radius) continue;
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
      outputLine[i] = end < 0 ? Infinity : (i - site) ** 2 + costs[active]!;
    }
  }

  const column = new Float64Array(height);
  return (mask: Uint8Array): Uint8Array => {
    if (mask.length !== previous.length) throw new Error('Invalid shore mask extent');
    rows.fill(first ? 1 : 0);
    if (!first) {
      for (let i = 0; i < mask.length; i++) {
        if (previous[i] !== mask[i]) rows[Math.floor(i / width)] = 1;
      }
    }
    for (let channel = 0; channel < 2; channel++) {
      const water = channel === 0;
      const distances = horizontal[channel]!;
      columns.fill(first ? 1 : 0);
      for (let z = 0; z < height; z++) {
        if (!rows[z]) continue;
        const base = z * width;
        for (let x = 0; x < width; x++) line[x] = (mask[base + x] !== 0) === water ? Infinity : 0;
        transform(width, row);
        for (let x = 0; x < width; x++) {
          const d = Math.min(radius * radius, row[x]!);
          if (d !== distances[base + x]) columns[x] = 1;
          distances[base + x] = d;
        }
      }
      for (let x = 0; x < width; x++) {
        if (!columns[x]) continue;
        for (let z = 0; z < height; z++) line[z] = distances[z * width + x]!;
        transform(height, column);
        for (let z = 0; z < height; z++) {
          const i = z * width + x;
          output[i * 2 + channel] = (mask[i] !== 0) === water
            ? Math.min(MAX_DISTANCE, Math.round((Math.sqrt(column[z]!) - 0.5) * SHORE_DISTANCE_STEPS_PER_TILE))
            : 0;
        }
      }
    }
    first = false;
    previous.set(mask);
    return output;
  };
}
