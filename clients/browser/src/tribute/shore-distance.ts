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
  // Distances at or beyond this radius all encode to the same byte.
  const radius = Math.ceil(MAX_DISTANCE / SHORE_DISTANCE_STEPS_PER_TILE + .5);
  const limit = radius * radius;
  const encoded = new Uint8Array(limit + 1);
  for (let i = 1; i <= limit; i++) {
    encoded[i] = Math.min(MAX_DISTANCE, Math.round((Math.sqrt(i) - .5) * SHORE_DISTANCE_STEPS_PER_TILE));
  }
  const horizontal = [new Uint16Array(previous.length), new Uint16Array(previous.length)];
  const firstRow = new Int32Array(width), lastRow = new Int32Array(width);
  const sites = new Int32Array(height + 2 * radius);
  const costs = new Int32Array(sites.length);
  const breaks = new Float64Array(sites.length);
  const row = new Uint8Array(width);
  let first = true;

  // Row sites all have cost zero. Two linear sweeps find the closest
  // site, with the first and last sites supplying the wrapped distances.
  function scanRow(mask: Uint8Array, z: number, water: boolean, distances: Uint16Array) {
    const base = z * width;
    let left = width + radius, right = -radius;
    for (let x = 0; x < width; x++) {
      if ((mask[base + x] !== 0) === water) continue;
      left = Math.min(left, x);
      right = x;
    }
    let d = width - right;
    for (let x = 0; x < width; x++) {
      if ((mask[base + x] !== 0) !== water) d = 0;
      row[x] = Math.min(radius, d++);
    }
    d = left + 1;
    for (let x = width - 1; x >= 0; x--) {
      if (row[x] === 0) d = 0;
      const nearest = Math.min(row[x]!, d++);
      const cost = nearest * nearest;
      if (cost === distances[base + x] && !first) continue;
      distances[base + x] = cost;
      firstRow[x] = Math.min(firstRow[x]!, z);
      lastRow[x] = z;
    }
  }

  // A changed site can only affect texels within radius. Include one
  // more radius of unchanged competitors for the exact lower envelope.
  // Across a seam, evaluate the whole column with both wrapped ends.
  function scanColumn(x: number, channel: number, distances: Uint16Array) {
    let from = firstRow[x]! - radius, to = lastRow[x]! + radius + 1;
    if (from < 0 || to > height) { from = 0; to = height; }
    const halo = Math.min(radius, height);
    let end = -1;
    for (let site = from - halo; site < to + halo; site++) {
      const z = site < 0 ? site + height : site >= height ? site - height : site;
      const cost = distances[z * width + x]!;
      if (cost === limit) continue;
      let start = -Infinity;
      while (end >= 0) {
        const prev = sites[end]!;
        start = (cost - costs[end]!) / (2 * (site - prev)) + (site + prev) * .5;
        if (start > breaks[end]!) break;
        end--;
      }
      sites[++end] = site;
      costs[end] = cost;
      breaks[end] = end === 0 ? -Infinity : start;
    }
    let active = 0;
    for (let z = from; z < to; z++) {
      while (active < end && breaks[active + 1]! < z) active++;
      const distance = end < 0 ? limit : (z - sites[active]!) ** 2 + costs[active]!;
      output[(z * width + x) * 2 + channel] = encoded[Math.min(limit, distance)]!;
    }
  }

  return (mask: Uint8Array): Uint8Array => {
    if (mask.length !== previous.length) throw new Error('Invalid shore mask extent');
    rows.fill(first ? 1 : 0);
    if (!first) {
      for (let z = 0; z < height; z++) {
        const end = (z + 1) * width;
        for (let i = z * width; i < end; i++) {
          if (mask[i] !== previous[i]) { rows[z] = 1; break; }
        }
      }
    }
    for (let channel = 0; channel < 2; channel++) {
      const distances = horizontal[channel]!;
      firstRow.fill(height);
      for (let z = 0; z < height; z++) {
        if (rows[z]) scanRow(mask, z, channel === 0, distances);
      }
      for (let x = 0; x < width; x++) {
        if (firstRow[x] !== height) scanColumn(x, channel, distances);
      }
    }
    first = false;
    previous.set(mask);
    return output;
  };
}
