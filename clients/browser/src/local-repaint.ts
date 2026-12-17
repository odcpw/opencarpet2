import type { TerrainPbrLayers } from './original-art-pack';

/** Double an indexed image without blending palette entries or sampling adjacent frames. */
export function smoothContours(src: Uint8Array, width: number, height: number): Uint8Array {
  if (width <= 0 || height <= 0 || src.length !== width * height) throw new Error('Invalid image extent');
  const dst = new Uint8Array(src.length * 4);
  const stride = 2 * width;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = y * width + x, j = 2 * (y * stride + x);
      const c = src[i]!;
      const n = y ? src[i - width]! : c, s = y + 1 < height ? src[i + width]! : c;
      const w = x ? src[i - 1]! : c, e = x + 1 < width ? src[i + 1]! : c;
      const corner = n !== s && w !== e;
      dst[j] = corner && n === w ? n : c;
      dst[j + 1] = corner && n === e ? n : c;
      dst[j + stride] = corner && s === w ? s : c;
      dst[j + stride + 1] = corner && s === e ? s : c;
    }
  }
  return dst;
}

export function paletteColors(indices: Uint8Array, palette: Uint8Array): Uint8Array {
  if (palette.length !== 768) throw new Error('Invalid RGB palette');
  const rgba = new Uint8Array(indices.length * 4);
  for (let i = 0; i < indices.length; i++) {
    const p = indices[i]! * 3;
    rgba[4*i] = palette[p]!;
    rgba[4*i+1] = palette[p+1]!;
    rgba[4*i+2] = palette[p+2]!;
    rgba[4*i+3] = 255;
  }
  return rgba;
}

/** Build the renderer's color and relief layers once per load, entirely in memory.
 * Keep the original indices for coastlines, animated colors and map rendering. */
export function paintTerrain(indices: Uint8Array, palette: Uint8Array): TerrainPbrLayers {
  const tileSize = 64, tileCount = indices.length / 1024;
  if (!Number.isInteger(tileCount) || tileCount < 1) throw new Error('Invalid terrain bank');
  const albedoRgba = new Uint8Array(tileCount * tileSize * tileSize * 4);
  const normalHeightRgba = new Uint8Array(albedoRgba.length);
  const luma = new Uint8Array(tileSize * tileSize);
  for (let tile = 0; tile < tileCount; tile++) {
    const source = indices.subarray(tile * 1024, (tile + 1) * 1024);
    const colors = paletteColors(smoothContours(source, 32, 32), palette);
    const offset = tile * colors.length;
    for (let i = 0; i < luma.length; i++) {
      luma[i] = (54 * colors[4*i]! + 183 * colors[4*i+1]! + 19 * colors[4*i+2]!) >> 8;
    }
    for (let i = 0; i < luma.length; i++) {
      // Tile-local relief avoids phantom ridges between unrelated atlas neighbours.
      const x = i % tileSize, w = x ? i - 1 : i, e = x + 1 < tileSize ? i + 1 : i;
      const n = i >= tileSize ? i - tileSize : i, s = i + tileSize < luma.length ? i + tileSize : i;
      const j = offset + 4 * i;
      for (let c = 0; c < 3; c++) {
        albedoRgba[j+c] = (4 * colors[4*i+c]! + colors[4*w+c]! + colors[4*e+c]! +
          colors[4*n+c]! + colors[4*s+c]! + 4) >> 3;
      }
      albedoRgba[j+3] = 255;
      const dx = (luma[w]! - luma[e]!) / 384, dy = (luma[n]! - luma[s]!) / 384;
      const scale = 127 / Math.sqrt(1 + dx*dx + dy*dy);
      normalHeightRgba[j] = 128 + Math.round(dx * scale);
      normalHeightRgba[j+1] = 128 + Math.round(dy * scale);
      normalHeightRgba[j+2] = 128 + Math.round(scale);
      normalHeightRgba[j+3] = luma[i]!;
    }
  }
  return { tileSize, tileCount, albedoRgba, normalHeightRgba };
}
