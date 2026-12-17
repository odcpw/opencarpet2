/** Per-feature graphics study controls. Numeric values are clamped to [0, 1]; 0 disables. */
export function tributeStudyParameters(query: URLSearchParams) {
  const read = (name: string) => {
    const value = query.get(name);
    if (value === null) return 1;
    const n = Number(value);
    return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 1;
  };
  return { relief: read('relief'), parallax: read('parallax'), sourceShade: read('sourceShade'),
    contact: read('contact'), mist: read('mist'), shafts: read('shafts'), reflection: read('reflection'), seams: read('seams') };
}
export type TributeStudyParameter = keyof ReturnType<typeof tributeStudyParameters>;

/** Original colors and source-luminance-derived surface properties, baked once per tile. */
export function sourceMaterialAtlas(tiles: Uint8Array, palette: Uint8Array, count: number) {
  const scale = 2, side = 32 * scale, width = 16 * side, height = Math.ceil(count / 16) * side;
  const data = new Uint8Array(width * height * 4);
  // Red=source luminance height, green=roughness proxy, blue=source palette index.
  const surface = new Uint8Array(width * height * 4);
  const light = new Float32Array(1024), spill = new Float32Array(1024);
  const panes = new Uint8Array(1024);
  const clamp = (v: number) => Math.max(0, Math.min(31, v));
  for (let tile = 0; tile < count; ++tile) {
    const offset = tile * 1024;
    spill.fill(0);
    panes.fill(0);
    for (let at = 0; at < 1024; ++at) {
      const p = tiles[offset + at]! * 3, r = palette[p]!, g = palette[p+1]!, b = palette[p+2]!;
      light[at] = (r * .3 + g * .6 + b * .1) / 255;
      if (r < 150 || g < 65 || g < b * 1.5 || r < g * 1.08) continue;
      panes[at] = 1;
      const x = at % 32, y = at >> 5;
      for (let dy = -6; dy <= 6; ++dy) for (let dx = -6; dx <= 6; ++dx) {
        const xx = x + dx, yy = y + dy;
        if (xx < 0 || xx > 31 || yy < 0 || yy > 31) continue;
        const i = yy * 32 + xx;
        spill[i] = Math.max(spill[i]!, Math.exp(-(dx*dx + dy*dy) / 8) * r / 255);
      }
    }
    for (let y = 0; y < side; ++y) for (let x = 0; x < side; ++x) {
      const sx = x >> 1, sy = y >> 1, at = sy * 32 + sx, p = tiles[offset + at]! * 3;
      const ax = (x & 1) ? 1 : -1, ay = (y & 1) ? 1 : -1;
      const dx = (light[at]! - light[sy * 32 + clamp(sx + ax)]!) * ax;
      const dy = (light[at]! - light[clamp(sy + ay) * 32 + sx]!) * ay;
      let bevel = Math.min(1.15, Math.max(.88, 1 - .52 * dx - .78 * dy));
      const out = ((Math.floor(tile / 16) * side + y) * width + (tile % 16) * side + x) * 4;
      // Keep the pane's painted highlights and sill in the original palette.
      if (panes[at]) bevel = 1;
      for (let ch = 0; ch < 3; ch++) data[out + ch] = Math.min(255, Math.round(palette[p + ch]! * bevel));
      // Mipmaps average this coverage on distant walls. Adjacent stone carries
      // a small spill value, below the threshold for an emitting pane.
      data[out + 3] = panes[at] ? 255 : Math.round(spill[at]! * 62);
      surface[out] = Math.round(light[at]! * 255);
      surface[out + 1] = Math.round(255 * Math.max(.45, Math.min(.96, .92 - .28 * light[at]!)));
      surface[out + 2] = tiles[offset + at]!;
      surface[out + 3] = 255;
    }
  }
  return { data, surface, width, height };
}
