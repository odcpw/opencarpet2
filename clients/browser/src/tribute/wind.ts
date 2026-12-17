import { Vector2 } from 'three';
import type { BiomeId } from './atmosphere.ts';

export interface WindSample {
  dirX: number;
  dirZ: number;
  speed: number;
  gust: number;
  time: number;
}

// Heading in radians, speeds in renderer units per second.
const PROFILES = {
  day:        { heading: 0.38, speed: 2.5, gust: 0.85, crosswind: 0.32, swirl: 0.48, phase: 0.5 },
  night:      { heading: 2.55, speed: 1.5, gust: 1.35, crosswind: 0.44, swirl: 0.65, phase: 2.2 },
  fire_night: { heading: -0.9, speed: 4.4, gust: 2.55, crosswind: 1.5,  swirl: 1.8,  phase: 1.3 },
  cave:       { heading: 1.18, speed: 0.5, gust: 0.26, crosswind: 0.13, swirl: 0.18, phase: 3.4 },
} satisfies Record<BiomeId, {
  heading: number;
  speed: number;
  gust: number;
  crosswind: number;
  swirl: number;
  phase: number;
}>;

const GUST_RATE = 0.11;
const SECOND_GUST_RATE = 0.23;
const CROSSWIND_RATE = 0.049;
// Integer harmonics of the 1,024-unit toroidal world match across its edges.
const SWIRL_WAVE = Math.PI * 2 * 9 / 1024;

// Translate a band of gusts with the integrated air velocity. Integer
// wave vectors close at both seams, including when the travel wraps.
// The broad front moves through an entire tree and nearby grasses. The
// short ripples bend flexible stems more than stiff branches.
export const plantWindGlsl=`
  uniform vec2 windTravel, windDir;
  uniform float windSpeed, windTime;
  float movingGust(vec2 root,float flexibility) {
    vec2 phase=(root-windTravel)*(6.28318530718/1024.);
    float front=sin(dot(phase,vec2(51.,7.)));
    float ripple=sin(dot(phase,vec2(117.,-43.))+.84*front);
    return windSpeed*(.54+.86*front+.47*flexibility*ripple);
  }
`;

export class WindField {
  readonly uniforms = {
    windDir: { value: new Vector2(1, 0) },
    windTravel: { value: new Vector2() },
    windSpeed: { value: 0 },
    windGust: { value: 0 },
    windTime: { value: 0 },
  };

  private readonly current: WindSample = { dirX: 1, dirZ: 0, speed: 0, gust: 0, time: 0 };
  private biome: BiomeId | undefined;
  private velocityX = 0;
  private velocityZ = 0;
  private uniformBiome: BiomeId | undefined;

  /** The result is reused by this field. Copy its components to retain a sample. */
  sample(timeSec: number, biome: BiomeId): WindSample {
    if (this.biome === biome && this.current.time === timeSec) return this.current;
    const profile = PROFILES[biome];
    const gust = 0.5 + 0.3 * Math.sin(timeSec * GUST_RATE + profile.phase)
      + 0.2 * Math.sin(timeSec * SECOND_GUST_RATE + profile.phase * 2);
    const along = profile.speed + profile.gust * gust;
    const across = profile.crosswind * Math.sin(timeSec * CROSSWIND_RATE + profile.phase);
    const x = Math.cos(profile.heading);
    const z = Math.sin(profile.heading);
    this.velocityX = x * along - z * across;
    this.velocityZ = z * along + x * across;
    const speed = Math.hypot(along, across);
    this.current.dirX = this.velocityX / speed;
    this.current.dirZ = this.velocityZ / speed;
    this.current.speed = speed;
    this.current.gust = gust;
    this.current.time = timeSec;
    this.biome = biome;
    return this.current;
  }

  /** Local horizontal velocity for particles, with a smooth, moving cross-flow. */
  vectorAt(x: number, z: number, timeSec: number, biome: BiomeId, out: Vector2): Vector2 {
    const sample = this.sample(timeSec, biome);
    const swirl = PROFILES[biome].swirl * (0.5 + sample.gust * 0.5);
    return out.set(
      this.velocityX + swirl * Math.sin(z * SWIRL_WAVE + timeSec * 0.38),
      this.velocityZ - swirl * Math.sin(x * SWIRL_WAVE - timeSec * 0.27),
    );
  }

  /** Integral of the global velocity from time zero, for scroll offsets at any frame. */
  displacementAt(timeSec: number, biome: BiomeId, out: Vector2): Vector2 {
    const { heading, speed, gust, crosswind, phase } = PROFILES[biome];
    const along = (speed + gust * 0.5) * timeSec + gust * (
      0.3 * (Math.cos(phase) - Math.cos(timeSec * GUST_RATE + phase)) / GUST_RATE
      + 0.2 * (Math.cos(phase * 2) - Math.cos(timeSec * SECOND_GUST_RATE + phase * 2)) / SECOND_GUST_RATE
    );
    const across = crosswind * (Math.cos(phase) - Math.cos(timeSec * CROSSWIND_RATE + phase)) / CROSSWIND_RATE;
    const x = Math.cos(heading);
    const z = Math.sin(heading);
    return out.set(x * along - z * across, z * along + x * across);
  }

  update(timeSec: number, biome: BiomeId): void {
    if (this.uniformBiome === biome && this.uniforms.windTime.value === timeSec) return;
    const sample = this.sample(timeSec, biome);
    this.uniforms.windDir.value.set(sample.dirX, sample.dirZ);
    const travel=this.displacementAt(timeSec,biome,this.uniforms.windTravel.value);
    // Keep the phase precise even when the browser has been open for days.
    travel.set(travel.x % 1024, travel.y % 1024);
    this.uniforms.windSpeed.value = sample.speed;
    this.uniforms.windGust.value = sample.gust;
    this.uniforms.windTime.value = sample.time;
    this.uniformBiome = biome;
  }
}
