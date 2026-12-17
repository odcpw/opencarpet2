import type { TerrainPlanes } from '../original-world-data';
import { hash } from './scenery-shape';

// Match the continuous soil colour under a meadow to the living blades above
// it. The diffuse-light bake already measures shelter and visible water.
// High ridges and the sunward side dry first. Steep ground sheds its soil.
export const pastureGlsl = `
  float soilMoisture(float h, vec3 n, vec3 sun, vec4 incident, float pockets, vec4 basin) {
    float bank=incident.b*(1.-smoothstep(1.,9.,h));
    float drought=.21*smoothstep(19.,84.,h)+.30*max(0.,dot(n.xz,sun.xz));
    float retention=.47*basin.r+.33*(basin.b-.5)-.21*basin.g;
    return clamp(.054+.81*pockets+.43*(1.-incident.r)+.72*bank
      +retention-.53*(1.-n.y)-drought,0.,1.);
  }
  vec3 pasture(float moisture) {
    #ifdef REALM_GROUND
      // Dry stems keep a straw tip even where the root has water.
      vec3 straw=mix(vec3(.682,.471,.247),vec3(.477,.403,.158),smoothstep(.18,.65,moisture));
      return mix(straw,vec3(.248,.306,.129),smoothstep(.52,.91,moisture));
    #else
      vec3 straw=mix(vec3(.58,.428,.21),vec3(.515,.51,.219),smoothstep(.04,.34,moisture));
      return mix(straw,vec3(.153,.30,.125),smoothstep(.27,.79,moisture));
    #endif
  }
`;

export const cell = (x:number,z:number) => ((z & 255) << 8) | (x & 255);

// Interpolated, periodic colonies instead of a different species per cell.
export function colony(x:number,z:number,salt:number): number {
  const i=x>>2, j=z>>2, u=(x&3)*.25, v=(z&3)*.25;
  const sample=(a:number,b:number)=>hash(((a&63)+((b&63)<<6))^salt);
  const top=sample(i,j)*(1-u)+sample(i+1,j)*u;
  const bottom=sample(i,j+1)*(1-u)+sample(i+1,j+1)*u;
  return top*(1-v)+bottom*v;
}

/** Only a real low shore can support a reed bed. A reflective bank tile
 * by itself can be a dry, raised face. Check across both map seams. */
export function dampMargin(planes:TerrainPlanes, water:Uint8Array|undefined, x:number, z:number): boolean {
  if (!water) return false;
  for (let dz=-1; dz<=1; dz++) for (let dx=-1; dx<=1; dx++) {
    const index=cell(x+dx,z+dz);
    if (water[index] && planes.heights[index]===0) return true;
  }
  return false;
}
