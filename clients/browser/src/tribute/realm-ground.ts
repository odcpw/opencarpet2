// The outdoor atlases start with seven unmixed materials. The rest of
// the natural bank consists of transitions painted in the same palette.
// Learn the pigments from this bank. Night has different palette indices
// and the same numerical tile in a cavern can mean something else entirely.
const AREA = 32 * 32;
const channels = [-1, 3, 2, 0, -1, 2, 1]; // RGBA = turf, snow, sand, rock

export function realmGround(tiles: Uint8Array) {
  const weights = new Float32Array(256 * 4);
  const totals = new Uint16Array(256);
  for (let tile = 0; tile < 7; tile++) {
    const channel = channels[tile]!;
    for (let i = tile * AREA; i < (tile + 1) * AREA; i++) {
      const ink = tiles[i]!;
      totals[ink]!++;
      if (channel >= 0) weights[4 * ink + channel]!++;
    }
  }
  for (let i = 0; i < weights.length; i++) weights[i]! /= totals[i >> 2] || 1;

  const turf = new Float32Array(256), snow = new Float32Array(256), sand = new Float32Array(256);
  turf[3] = snow[6] = sand[2] = sand[5] = 1;
  for (let tile = 35; tile < Math.min(152, tiles.length / AREA); tile++) {
    let grass = 0, ice = 0, dust = 0;
    for (let i = tile * AREA; i < (tile + 1) * AREA; i++) {
      const offset = 4 * tiles[i]!;
      grass += weights[offset]!;
      ice += weights[offset + 1]!;
      dust += weights[offset + 2]!;
    }
    // Suppress isolated flecks of paint in a crack or a single pebble.
    turf[tile] = grass > .04 * AREA ? grass / AREA : 0;
    snow[tile] = ice / AREA;
    sand[tile] = dust / AREA;
  }
  return { turf, snow, sand, weights, tiles };
}

export type RealmGround = ReturnType<typeof realmGround>;

// Use a spare layer of the existing landscape sampler. Keep the exact
// paint on mixed tiles. Pure plates stay uniform through the mip chain,
// even when shaded colours overlap another material's palette.
export function paintGround(layer: Uint8Array, ground: RealmGround) {
  const { weights, tiles } = ground;
  for (let tile = 0; tile < 152; tile++) {
    if (tile === 0 || (tile >= 7 && tile < 35)) continue;
    const channel = channels[tile] ?? -1;
    const origin = 32 * ((tile & 15) + 512 * (tile >> 4));
    for (let i = 0; i < AREA; i++) {
      const p = 4 * (origin + (i & 31) + 512 * (i >> 5));
      if (tile < 7) {
        if (channel >= 0) layer[p + channel] = 255;
      } else {
        const offset = 4 * tiles[tile * AREA + i]!;
        for (let j = 0; j < 4; j++) layer[p + j] = Math.round(255 * weights[offset + j]!);
      }
    }
  }
}

export const realmGroundGlsl = `
  vec4 groundPaint(vec2 du1, vec2 du2, vec4 mineral) {
    // Source pigments, sampled with the terrain's actual
    // rotation. Clamp the footprint inside this material.
    #ifdef PBR_TILES
      vec2 local=vTileUv;
      vec2 footprint=max(abs(du1),abs(du2));
    #else
      vec2 local=(fract(vTileUv*atlasGrid)*32.-.5)/31.;
      vec2 footprint=max(abs(du1),abs(du2))*atlasGrid;
    #endif
    float lod=clamp(log2(max(1.,32.*max(footprint.x,footprint.y))),1.3,3.);
    float margin=exp2(ceil(lod))/64.;
    vec2 cell=vec2(mod(tileId,16.),floor(tileId/16.));
    vec2 sampleAt=clamp(local+.061*(mineral.ba-.5),margin,1.-margin);
    return textureLod(landscape,vec3((cell+sampleAt)/16.,6.),lod);
  }

  // Sand ripples run across the prevailing wind. The phase repeats at
  // both map seams. Grains settle over time, so the ridges stay put
  // while individual gusts pass through the scrub.
  void windblownSand(vec3 point, vec3 dx, vec3 dy, vec3 slope, float sand,
                     vec4 swale, vec4 detail, float wear, float talus,
                     inout vec3 albedo, inout vec3 normal, inout float stone) {
    float sheet=sand*smoothstep(.68,.92,slope.y+.14*wear)*(1.-.89*talus);
    if (sheet<.003) return;
    vec2 p=point.xz;
    vec2 wave=vec2(1376.,550.)/1024.;
    float footprint=abs(dot(dx.xz,wave))+abs(dot(dy.xz,wave));
    float fade=1.-smoothstep(.054,.245,footprint);
    // One broad windward slope and a short lee face. Swales warp and
    // split the crests. Filter the finer harmonic before the main ridge.
    float eddy=sin(dot(p,vec2(-87.,112.))*.006135923);
    float phase=6.2831853*(dot(p,wave)+.15*point.y+.29*eddy+.59*wear+.48*(swale.b-.5));
    float a=sin(phase), b=cos(phase);
    float fine=1.-smoothstep(.026,.13,footprint);
    float lee=b-.39*fine*(b*b-a*a);
    float ridges=fade*smoothstep(.29,.70,swale.a+.32*wear+.12*eddy);
    float grit=detail.b-.5;
    vec3 grain=mix(vec3(.566,.342,.173),vec3(.855,.695,.49),.51+.71*wear);
    grain*=1.+.32*grit+ridges*(.051*a+.087*lee-.051*fine*max(0.,a));
    albedo=mix(albedo,grain,sheet*(.42+.39*swale.a));
    normal=normalize(mix(normal,slope,sheet*.68)
      -sheet*ridges*lee*vec3(.092,0.,.037));
    stone*=1.-.81*sheet;
  }
`;
