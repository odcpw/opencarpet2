import type { PerspectiveCamera } from 'three';
import { marbleHash } from './recipe';

export function pack(r: number, g: number, b: number): number {
  return (255 << 24) | ((b & 255) << 16) | ((g & 255) << 8) | (r & 255);
}

const skyWidth = 512, skyHeight = 128, tau = Math.PI * 2;
const clamp = (value: number) => Math.min(1, Math.max(0, value));
const smooth = (t: number) => t * t * (3 - 2 * t);

function noise(x: number, y: number): number {
  const a = Math.floor(x), b = Math.floor(y), u = smooth(x - a), v = smooth(y - b);
  const top = marbleHash(a, b, 2) * (1 - u) + marbleHash(a + 1, b, 2) * u;
  const bottom = marbleHash(a, b + 1, 2) * (1 - u) + marbleHash(a + 1, b + 1, 2) * u;
  return top + (bottom - top) * v;
}

function bakeSky(): Uint32Array {
  const pixels = new Uint32Array(skyWidth * skyHeight);
  for (let y = 0; y < skyHeight; y++) for (let x = 0; x < skyWidth; x++) {
    const altitude = y / (skyHeight - 1) * Math.PI / 2;
    const theta = x / skyWidth * tau - Math.PI;
    const t = Math.sin(altitude), fade = smooth(clamp(t * 2));
    const sx = Math.cos(theta), sz = Math.sin(theta);
    const sun = Math.max(0, -sx * .80 - sz * .60) ** 8 * Math.exp(-t * 8);
    const moon = (sx * .473 - sz * .852) * Math.cos(altitude) + .235 * t;
    const moonHalo = 38 * Math.max(0, moon) ** 170;
    const disk = 135 * smooth(clamp((moon - .9995) * 4900));
    const px = sx * 4 / (t + .27), pz = sz * 4 / (t + .27);
    const cloud = noise(px, pz) * .64 + noise(px * 2.2 - 8, pz * 2.2) * .26 + noise(px * 5.4, pz * 5.4 - 21) * .10;
    const cover = smooth(clamp((cloud - .44) * 4.8)) * smooth(clamp(t * 15));
    const star = t > .25 && marbleHash(x, y, 120) > .9985 ? 49 * (1 - cover) : 0;
    const light = (disk + moonHalo) * (1 - cover * .65) + star;
    pixels[y * skyWidth + x] = pack(
      Math.min(255, 83 - 52 * fade + 104 * sun - cover * (17 + 24 * sun) + light),
      Math.min(255, 75 - 36 * fade + 48 * sun - cover * 15 + light),
      Math.min(255, 104 - 39 * fade + 10 * sun - cover * 17 + light),
    );
  }
  return pixels;
}

export class CpuSky {
  private readonly sky = bakeSky();

  draw(pixels: Uint32Array, depth: Float32Array, width: number, height: number, camera: PerspectiveCamera, time: number): void {
    const e = camera.matrixWorld.elements;
    const eye = e[13]! + 2.8;
    const sx = 2 / (width * camera.projectionMatrix.elements[0]!);
    const sy = 2 / (height * camera.projectionMatrix.elements[5]!);
    // Rays are nearly parallel over neighboring pixels at this resolution.
    const tile = 2;
    for (let y = 0; y < height; y += tile) {
      const b = (height * .5 - y - tile * .5) * sy;
      const baseX = e[4]! * b - e[8]!, baseY = e[5]! * b - e[9]!, baseZ = e[6]! * b - e[10]!;
      for (let x = 0; x < width; x += tile) {
        const a = (x + tile * .5 - width * .5) * sx;
        const dx = baseX + e[0]! * a, dy = baseY + e[1]! * a, dz = baseZ + e[2]! * a;
        const azimuth = Math.atan2(dz, dx);
        const skyX = (azimuth / tau + .5) * skyWidth;
        const column = Math.floor(skyX) & (skyWidth - 1);
        let color, waterDepth = 0;
        if (dy >= 0) {
          const skyY = Math.atan2(dy, Math.sqrt(dx * dx + dz * dz)) * (skyHeight - 1) * 2 / Math.PI;
          const row = Math.floor(skyY), right = (column + 1) & (skyWidth - 1);
          const a = this.sky[row * skyWidth + column]!, b = this.sky[row * skyWidth + right]!;
          const c = this.sky[Math.min(skyHeight - 1, row + 1) * skyWidth + column]!;
          const d = this.sky[Math.min(skyHeight - 1, row + 1) * skyWidth + right]!;
          const u = skyX - Math.floor(skyX), v = skyY - row;
          const mix = (shift: number) => (((a >>> shift) & 255) * (1 - u) + ((b >>> shift) & 255) * u) * (1 - v) +
            (((c >>> shift) & 255) * (1 - u) + ((d >>> shift) & 255) * u) * v;
          color = pack(mix(0), mix(8), mix(16));
        } else {
          const distance = eye / -dy;
          waterDepth = 1 / distance;
          const shade = Math.min(.91, distance / 157);
          const phase = distance * (dx * .74 + dz * .48) - time * 1.5;
          const swell = (Math.cos(phase) + Math.cos(phase * 1.86 + dx * 8 + time * .9)) * (1 - shade);
          const reflectedSun = Math.max(0, Math.cos(azimuth + 2.5));
          const gleam = Math.max(0, reflectedSun - .76) * Math.max(0, swell + .43) * 62;
          const horizon = this.sky[column]!;
          color = pack(32 + ((horizon & 255) - 35) * shade + 5 * swell + gleam,
            53 + (((horizon >>> 8) & 255) - 54) * shade + 5 * swell + gleam * .44,
            70 + (((horizon >>> 16) & 255) - 70) * shade + 4 * swell + gleam * .22);
        }
        const offset = y * width + x;
        pixels[offset] = color;
        depth[offset] = waterDepth;
        if (x + 1 < width) { pixels[offset + 1] = color; depth[offset + 1] = waterDepth; }
        if (y + 1 < height) {
          pixels[offset + width] = color;
          depth[offset + width] = waterDepth;
          if (x + 1 < width) { pixels[offset + width + 1] = color; depth[offset + width + 1] = waterDepth; }
        }
      }
    }
  }
}
