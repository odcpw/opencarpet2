/** The source VGA1 split map; the right-hand 127 columns remain transparent. */
import type { TerrainPlanes } from './original-world-data';

type MapCamera = { x: number; y: number; yaw: number };

export function splitMapProjection(camera: MapCamera, sineTable: DataView) {
  const sine = (yaw: number) => (408 * sineTable.getInt32((yaw & 2047) * 4, true)) >> 16;
  const sin = sine(camera.yaw), cos = sine(camera.yaw + 512);
  const stepX = Math.trunc(200 * cos / 191), stepY = Math.trunc(200 * sin / 191);
  const rowX = camera.x - Math.trunc((191 * stepX - 200 * sin) / 2);
  const rowY = camera.y - Math.trunc((200 * cos + 191 * stepY) / 2);
  return { rowX, rowY, stepX, stepY, sin, cos };
}

export function mapTileColor(tile: number, planes: TerrainPlanes, shadeLut: Uint8Array, mapColors: Uint8Array, cave: boolean) {
  if (cave && (planes.angles[tile]! & 8)) return 0;
  return shadeLut[(planes.shades[tile]! << 8) | mapColors[planes.types[tile]!]!]!;
}

export function sourceSplitMap(camera: MapCamera, planes: TerrainPlanes,
  sineTable: DataView, shadeLut: Uint8Array, mapColors: Uint8Array, divider: number, cave: boolean): Uint8Array {
  let { rowX, rowY, stepX, stepY, sin, cos } = splitMapProjection(camera,sineTable);
  const frame = new Uint8Array(320 * 200);
  for (let row = 0; row < 200; row++, rowX -= sin, rowY += cos) {
    let x = rowX, y = rowY;
    const start = row * 320;
    for (let col = 0; col < 191; col++, x += stepX, y += stepY) {
      const tile = (((y >> 8) & 255) << 8) | ((x >> 8) & 255);
      frame[start + col] = mapTileColor(tile,planes,shadeLut,mapColors,cave);
    }
    frame[start + 191] = frame[start + 192] = divider;
  }
  return frame;
}

/** Use the same camera rotation, tile coverage and shade bank as the source minimap. */
export function sourceMinimap(camera: { x: number; y: number; yaw: number }, planes: TerrainPlanes,
  shades: Uint8Array, colors: Uint8Array): number[] {
  const angle = camera.yaw * Math.PI / 1024;
  const sin = Math.floor(Math.sin(angle) * 256), cos = Math.floor(Math.cos(angle) * 256);
  const ox = camera.x - Math.trunc(64 * (cos - sin)), oy = camera.y - Math.trunc(64 * (cos + sin));
  const result = new Array<number>(4096);
  for (let y = 0; y < 64; y++) for (let x = 0; x < 64; x++) {
    const tx = ((ox - y * 2 * sin + x * 2 * cos) >> 8) & 255, ty = ((oy + y * 2 * cos + x * 2 * sin) >> 8) & 255;
    const at = ty * 256 + tx; result[y * 64 + x] = shades[(planes.shades[at]! << 8) | colors[planes.types[at]!]!]!;
  }
  return result;
}
