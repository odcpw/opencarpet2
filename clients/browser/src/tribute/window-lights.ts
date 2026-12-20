import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldAssetManifest } from '../original-world-data';
import type { TerrainPbrLayers } from '../original-art-pack';

const WINDOW_LIGHTS = 6;

interface WindowTile { u: number; v: number; strength: number }

/** Locate practical lights from the pack's warm emissive texels and native tile placement. */
export class WindowLights {
  readonly uniforms = {
    windowCount: { value: 0 },
    windowPos: { value: Array.from({ length: WINDOW_LIGHTS }, () => new THREE.Vector4()) },
  };
  private readonly tiles: (WindowTile | undefined)[] = [];
  private readonly groups: WorldAssetManifest['terrain']['uv_groups'];
  private readonly distances = new Float64Array(WINDOW_LIGHTS);
  private planes?: TerrainPlanes;
  private lastEyeX = Infinity;
  private lastEyeZ = Infinity;

  constructor(pbr: TerrainPbrLayers, groups: WorldAssetManifest['terrain']['uv_groups']) {
    this.groups = groups;
    this.setMaterials(pbr);
  }

  setMaterials(pbr: TerrainPbrLayers): void {
    this.tiles.length = 0;
    this.planes = undefined;
    this.uniforms.windowCount.value = 0;
    const { tileSize, tileCount, emissiveRgba } = pbr;
    if (!emissiveRgba) return;
    for (let tile = 0; tile < tileCount; tile++) {
      let total = 0, u = 0, v = 0;
      for (let y = 0; y < tileSize; y += 2) for (let x = 0; x < tileSize; x += 2) {
        const at = ((tile * tileSize + y) * tileSize + x) * 4;
        const red = emissiveRgba[at]!, green = emissiveRgba[at + 1]!, blue = emissiveRgba[at + 2]!;
        if (red < 48 || green < 16 || blue * 1.6 > green) continue;
        const weight = red / 255;
        total += weight;
        u += (x + .5) * weight;
        v += (y + .5) * weight;
      }
      if (total > 1) this.tiles[tile] = { u: u / (tileSize * total), v: v / (tileSize * total),
        strength: Math.min(1, Math.sqrt(300 * total / (tileSize * tileSize))) };
    }
  }

  update(planes: TerrainPlanes, eye: THREE.Vector3): void {
    if (this.planes === planes && Math.hypot(wrappedDelta(eye.x,this.lastEyeX),wrappedDelta(eye.z,this.lastEyeZ)) < 1.5) return;
    this.planes = planes;
    this.lastEyeX = eye.x;
    this.lastEyeZ = eye.z;
    const { windowCount, windowPos } = this.uniforms;
    windowCount.value = 0;
    this.distances.fill(Infinity);
    const eyeX = Math.floor(eye.x / 4), eyeZ = Math.floor(eye.z / 4);
    for (let z = eyeZ - 15; z <= eyeZ + 15; z++) for (let x = eyeX - 15; x <= eyeX + 15; x++) {
      const at = ((z & 255) << 8) | (x & 255);
      const lamp = this.tiles[planes.types[at]!];
      if (!lamp) continue;
      const [origin, east, south] = this.groups[(planes.angles[at]! >> 4) & 7]!;
      const a = east![0]! - origin![0]!, b = south![0]! - origin![0]!;
      const c = east![1]! - origin![1]!, d = south![1]! - origin![1]!;
      const u = lamp.u - origin![0]!, v = 1 - lamp.v - origin![1]!;
      const determinant = a * d - b * c;
      if (determinant === 0) continue;
      const wx = (x + (d * u - b * v) / determinant) * 4;
      const wz = (z + (a * v - c * u) / determinant) * 4;
      const wy = terrainHeight(planes, wx, wz) + .85;
      const distance = (eye.x-wx)**2 + (eye.z-wz)**2 + (eye.y-wy)**2;
      let i = WINDOW_LIGHTS - 1;
      if (distance >= this.distances[i]!) continue;
      while (i > 0 && distance < this.distances[i - 1]!) {
        this.distances[i] = this.distances[i - 1]!;
        windowPos.value[i]!.copy(windowPos.value[i - 1]!);
        i--;
      }
      this.distances[i] = distance;
      windowPos.value[i]!.set(wx,wy,wz,lamp.strength);
      windowCount.value = Math.min(windowCount.value + 1, WINDOW_LIGHTS);
    }
  }
}

export const windowLightingGlsl = `
  uniform int windowCount;
  uniform vec4 windowPos[${WINDOW_LIGHTS}];
  vec3 windowSpill(vec3 p,vec3 n,vec3 view,float wet) {
    vec3 spill = vec3(0.);
    for (int i = 0; i < ${WINDOW_LIGHTS}; i++) {
      if (i >= windowCount) break;
      vec3 delta = windowPos[i].xyz-p;
      float d2 = dot(delta,delta);
      if (d2 >= 196.) continue;
      vec3 l = delta * inversesqrt(max(.01,d2));
      float facing = max(0.,dot(n,l));
      float spec = wet*pow(max(0.,dot(n,normalize(l+view))),42.);
      float a = (1.-smoothstep(24.,196.,d2))/(1.+.16*d2);
      spill += windowPos[i].w * a * (.4*facing+.65*spec) * vec3(.95,.36,.065);
    }
    return spill;
  }
`;
