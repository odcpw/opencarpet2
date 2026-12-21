/**
 * Clean-room switchable atmosphere & biome presets for the rebooted Magic Carpet II tribute.
 * Flagship default: `arabian_nights` ("as if Bullfrog made it today").
 */

export type AtmospherePresetId = 'arabian_nights' | 'storybook_gold';
export type BiomeId = 'day' | 'night' | 'fire_night' | 'cave';
export type BiomeKind = BiomeId;
export type QualityTier = 'ultra' | 'laptop';
export const CAVE_FOG_DENSITY = 0.020;

// Even molten rock, which stays visible longest, transmits less than
// 2e-11 at four optical depths. Projection depth is a lower bound on
// radial distance, so this remains conservative at the screen edges.
export function caveHorizon(density: number): number {
  return Math.min(900, 4 / density);
}

export interface BiomeWeather {
  readonly cloudDensity: number;
  readonly cloudSpeed: number;
  readonly sunGlow: number;
  readonly moteColor: [number, number, number];
  readonly moteCount: number;
  readonly moteSpeed: number;
  readonly horizonTint: [number, number, number];
  readonly zenithTint: [number, number, number];
}

export interface BiomePalette {
  readonly biome: BiomeId;
  readonly weather: BiomeWeather;
  readonly skyZenith: [number, number, number];
  readonly skyHorizon: [number, number, number];
  readonly cloudTint: [number, number, number];
  readonly sunColor: [number, number, number];
  readonly sunDir: [number, number, number];
  readonly fogColor: number;
  readonly fogDensity: number;
  readonly hemiSky: number;
  readonly hemiGround: number;
  readonly hemiIntensity: number;
  readonly dirColor: number;
  readonly dirIntensity: number;
  readonly sandColor: [number, number, number];
  readonly grassColor: [number, number, number];
  readonly rockColor: [number, number, number];
  readonly snowOrPeakColor: [number, number, number];
  readonly waterDeep: [number, number, number];
  readonly waterShallow: [number, number, number];
  readonly waterFoam: [number, number, number];
  readonly starStrength: number;
  readonly moonCrescent: boolean;
  readonly isCave: boolean;
}

export interface AtmospherePreset {
  readonly id: AtmospherePresetId;
  readonly label: string;
  readonly biomes: Record<BiomeKind, BiomePalette>;
}

export const ATMOSPHERE_PRESETS: Record<AtmospherePresetId, AtmospherePreset> = {
  arabian_nights: {
    id: 'arabian_nights',
    label: 'Dark 90s Arabian Nights',
    biomes: {
      day: {
        biome: 'day',
        weather: {
          cloudDensity: 0.48, cloudSpeed: 1, sunGlow: 1,
          moteColor: [1, 0.86, 0.49], moteCount: 160, moteSpeed: 0.32,
          horizonTint: [0.70, 0.72, 0.88], zenithTint: [0.29, 0.42, 0.69],
        },
        skyZenith: [0.29, 0.42, 0.69],
        skyHorizon: [0.62, 0.68, 0.86],
        cloudTint: [0.86, 0.80, 0.81],
        sunColor: [1.0, 0.86, 0.60],
        sunDir: [-0.42, 0.48, 0.76],
        fogColor: 0xb6c1dc,
        fogDensity: 0.00165,
        hemiSky: 0xa8dcf6,
        hemiGround: 0x816246,
        hemiIntensity: 1.3,
        dirColor: 0xffda99,
        dirIntensity: 2.4,
        sandColor: [0.79, 0.59, 0.33],
        grassColor: [0.27, 0.44, 0.22],
        rockColor: [0.44, 0.34, 0.27],
        snowOrPeakColor: [0.74, 0.63, 0.51],
        waterDeep: [0.032, 0.105, 0.22],
        waterShallow: [0.046, 0.36, 0.35],
        waterFoam: [0.76, 0.62, 0.48],
        starStrength: 0,
        moonCrescent: false,
        isCave: false,
      },
      night: {
        biome: 'night',
        weather: {
          cloudDensity: 0.39, cloudSpeed: 1, sunGlow: 0.23,
          moteColor: [0.49, 0.72, 1], moteCount: 120, moteSpeed: 0.25,
          horizonTint: [0.025, 0.034, 0.075], zenithTint: [0.009, 0.014, 0.042],
        },
        skyZenith: [0.009, 0.014, 0.042],
        skyHorizon: [0.023, 0.034, 0.080],
        cloudTint: [0.072, 0.091, 0.15],
        sunColor: [0.78, 0.90, 1.0],
        sunDir: [0.978, 0.204, -0.055],
        fogColor: 0x171d36,
        fogDensity: 0.00245,
        hemiSky: 0x7aa4e8,
        hemiGround: 0x15141c,
        hemiIntensity: 1.15,
        dirColor: 0xbad5ff,
        dirIntensity: 2.35,
        sandColor: [0.24, 0.22, 0.27],
        grassColor: [0.11, 0.17, 0.16],
        rockColor: [0.15, 0.15, 0.21],
        snowOrPeakColor: [0.36, 0.39, 0.48],
        waterDeep: [0.008, 0.024, 0.068],
        waterShallow: [0.025, 0.08, 0.14],
        waterFoam: [0.46, 0.56, 0.72],
        starStrength: 0.67,
        moonCrescent: true,
        isCave: false,
      },
      fire_night: {
        biome: 'fire_night',
        weather: {
          cloudDensity: 0.64, cloudSpeed: 1.1, sunGlow: 0.19,
          moteColor: [1, 0.40, 0.12], moteCount: 256, moteSpeed: 1.8,
          horizonTint: [0.043, 0.032, 0.037], zenithTint: [0.015, 0.017, 0.025],
        },
        skyZenith: [0.012, 0.015, 0.022],
        skyHorizon: [0.030, 0.028, 0.037],
        cloudTint: [0.044, 0.045, 0.055],
        sunColor: [1, 0.45, 0.20],
        sunDir: [-0.44, 0.13, 0.88],
        fogColor: 0x211b22,
        fogDensity: 0.0026,
        hemiSky: 0x95aac1,
        hemiGround: 0x604449,
        hemiIntensity: 1.25,
        dirColor: 0xff9a64,
        dirIntensity: 2.0,
        sandColor: [0.42, 0.27, 0.23],
        grassColor: [0.29, 0.24, 0.17],
        rockColor: [0.23, 0.18, 0.20],
        snowOrPeakColor: [0.43, 0.31, 0.30],
        waterDeep: [0.034, 0.051, 0.066],
        waterShallow: [0.067, 0.095, 0.115],
        waterFoam: [0.76, 0.45, 0.34],
        starStrength: 0.08,
        moonCrescent: false,
        isCave: false,
      },
      cave: {
        biome: 'cave',
        weather: {
          cloudDensity: 0, cloudSpeed: 0, sunGlow: 0,
          moteColor: [1, 0.67, 0.24], moteCount: 0, moteSpeed: 0.11,
          horizonTint: [0, 0, 0], zenithTint: [0, 0, 0],
        },
        skyZenith: [0, 0, 0],
        skyHorizon: [0, 0, 0],
        cloudTint: [0, 0, 0],
        sunColor: [0, 0, 0],
        sunDir: [0.1, -0.85, 0.5],
        fogColor: 0x020204,
        fogDensity: CAVE_FOG_DENSITY,
        hemiSky: 0x0b0c10,
        hemiGround: 0x090504,
        hemiIntensity: 0.10,
        dirColor: 0xff7b42,
        dirIntensity: 0,
        sandColor: [0.19, 0.14, 0.13],
        grassColor: [0.17, 0.19, 0.14],
        rockColor: [0.12, 0.1, 0.11],
        snowOrPeakColor: [0.28, 0.21, 0.19],
        waterDeep: [0.75, 0.14, 0.02],
        waterShallow: [1.0, 0.48, 0.08],
        waterFoam: [1.0, 0.76, 0.28],
        starStrength: 0.0,
        moonCrescent: false,
        isCave: true,
      },
    },
  },
  storybook_gold: {
    id: 'storybook_gold',
    label: 'Vibrant Storybook Fantasy',
    biomes: {
      day: {
        biome: 'day',
        weather: {
          cloudDensity: 0.56, cloudSpeed: 0.86, sunGlow: 1.1,
          moteColor: [1, 0.91, 0.63], moteCount: 176, moteSpeed: 0.36,
          horizonTint: [0.89, 0.86, 0.62], zenithTint: [0.11, 0.40, 0.77],
        },
        skyZenith: [0.12, 0.38, 0.74],
        skyHorizon: [0.53, 0.78, 0.84],
        cloudTint: [0.98, 0.92, 0.84],
        sunColor: [1.0, 0.94, 0.76],
        sunDir: [-0.4, 0.55, 0.72],
        fogColor: 0x98c7cf,
        fogDensity: 0.0014,
        hemiSky: 0xdcf0ff,
        hemiGround: 0x5c4a32,
        hemiIntensity: 1.5,
        dirColor: 0xffe9be,
        dirIntensity: 2.6,
        sandColor: [0.84, 0.68, 0.43],
        grassColor: [0.34, 0.54, 0.24],
        rockColor: [0.54, 0.43, 0.36],
        snowOrPeakColor: [0.86, 0.84, 0.8],
        waterDeep: [0.04, 0.24, 0.44],
        waterShallow: [0.12, 0.56, 0.58],
        waterFoam: [0.94, 0.97, 0.98],
        starStrength: 0.0,
        moonCrescent: false,
        isCave: false,
      },
      night: {
        biome: 'night',
        weather: {
          cloudDensity: 0.44, cloudSpeed: 0.9, sunGlow: 0.26,
          moteColor: [0.58, 0.84, 1], moteCount: 144, moteSpeed: 0.29,
          horizonTint: [0.22, 0.30, 0.48], zenithTint: [0.044, 0.07, 0.18],
        },
        skyZenith: [0.025, 0.06, 0.16],
        skyHorizon: [0.12, 0.22, 0.38],
        cloudTint: [0.22, 0.28, 0.42],
        sunColor: [0.82, 0.92, 1.0],
        sunDir: [0.978, 0.204, -0.055],
        fogColor: 0x4e6397,
        fogDensity: 0.0018,
        hemiSky: 0x9ac6ff,
        hemiGround: 0x262936,
        hemiIntensity: 1.4,
        dirColor: 0xc2ddff,
        dirIntensity: 2.2,
        sandColor: [0.38, 0.36, 0.44],
        grassColor: [0.18, 0.31, 0.28],
        rockColor: [0.28, 0.29, 0.37],
        snowOrPeakColor: [0.58, 0.64, 0.74],
        waterDeep: [0.02, 0.09, 0.22],
        waterShallow: [0.06, 0.24, 0.36],
        waterFoam: [0.68, 0.78, 0.92],
        starStrength: 0.9,
        moonCrescent: true,
        isCave: false,
      },
      fire_night: {
        biome: 'fire_night',
        weather: {
          cloudDensity: 0.55, cloudSpeed: 0.95, sunGlow: 1.3,
          moteColor: [1, 0.56, 0.24], moteCount: 224, moteSpeed: 1.5,
          horizonTint: [0.74, 0.29, 0.15], zenithTint: [0.18, 0.09, 0.21],
        },
        skyZenith: [0.14, 0.073, 0.17],
        skyHorizon: [0.45, 0.17, 0.13],
        cloudTint: [0.37, 0.20, 0.24],
        sunColor: [1.0, 0.58, 0.29],
        sunDir: [-0.44, 0.13, 0.88],
        fogColor: 0xc67956,
        fogDensity: 0.0026,
        hemiSky: 0xedaa8c,
        hemiGround: 0xb1603f,
        hemiIntensity: 1.45,
        dirColor: 0xffac72,
        dirIntensity: 2.15,
        sandColor: [0.55, 0.35, 0.26],
        grassColor: [0.38, 0.30, 0.21],
        rockColor: [0.29, 0.22, 0.26],
        snowOrPeakColor: [0.52, 0.4, 0.37],
        waterDeep: [0.13, 0.045, 0.06],
        waterShallow: [0.35, 0.13, 0.09],
        waterFoam: [0.87, 0.56, 0.42],
        starStrength: 0.12,
        moonCrescent: false,
        isCave: false,
      },
      cave: {
        biome: 'cave',
        weather: {
          cloudDensity: 0, cloudSpeed: 0, sunGlow: 0,
          moteColor: [1, 0.67, 0.24], moteCount: 0, moteSpeed: 0.15,
          horizonTint: [0, 0, 0], zenithTint: [0, 0, 0],
        },
        skyZenith: [0, 0, 0],
        skyHorizon: [0, 0, 0],
        cloudTint: [0, 0, 0],
        sunColor: [0, 0, 0],
        sunDir: [0.1, -0.85, 0.5],
        fogColor: 0x020204,
        fogDensity: CAVE_FOG_DENSITY,
        hemiSky: 0x0b0c10,
        hemiGround: 0x090504,
        hemiIntensity: 0.10,
        dirColor: 0xff9458,
        dirIntensity: 0,
        sandColor: [0.32, 0.24, 0.22],
        grassColor: [0.25, 0.3, 0.2],
        rockColor: [0.22, 0.19, 0.21],
        snowOrPeakColor: [0.46, 0.38, 0.34],
        waterDeep: [0.85, 0.22, 0.04],
        waterShallow: [1.0, 0.62, 0.16],
        waterFoam: [1.0, 0.86, 0.42],
        starStrength: 0.0,
        moonCrescent: false,
        isCave: true,
      },
    },
  },
};

export function biomeFromMapType(mapType: number, paletteBlackRed = 0): BiomeKind {
  // The retail bridge uses map type 1 for both night palettes. PALF lifts black.
  return mapType === 2 ? 'cave' : mapType === 1 ? (paletteBlackRed > 0 ? 'fire_night' : 'night') : 'day';
}

// Palette overrides used by the smooth Living World renderer only.
const base = ATMOSPHERE_PRESETS.arabian_nights.biomes;
export const livingNights: Record<BiomeKind, BiomePalette> = {
  cave: base.cave,
  day: {
    ...base.day,
    weather: {
      ...base.day.weather,
      cloudDensity: 0.38, cloudSpeed: 1, sunGlow: 1.23,
      horizonTint: [0.65, 0.572, 0.559], zenithTint: [0.068, 0.22, 0.286],
    },
    skyZenith: [0.033, 0.158, 0.24],
    skyHorizon: [1, 0.733, 0.461],
    cloudTint: [0.67, 0.55, 0.50],
    sunColor: [1, 0.694, 0.28],
    sunDir: [-0.775, 0.128, -1],
    fogColor: 0xbfd0d3,
    fogDensity: 0.0035,
    waterDeep: [0.015, 0.288, 0.329],
    waterShallow: [0.08, 0.653, 0.545],
    waterFoam: [0.89, 0.88, 0.68],
  },
  night: {
    ...base.night,
    weather: {
      ...base.night.weather,
      horizonTint: [0.16, 0.215, 0.32], zenithTint: [0.015, 0.023, 0.074],
    },
    skyHorizon: [0.084, 0.174, 0.257],
    cloudTint: [0.115, 0.145, 0.20],
    sunDir: [0.426, 0.263, -0.865],
    fogColor: 0x55728d,
  },
  fire_night: {
    ...base.fire_night,
    weather: {
      ...base.fire_night.weather,
      horizonTint: [0.33, 0.11, 0.067], zenithTint: [0.015, 0.017, 0.025],
    },
    skyHorizon: [0.195, 0.068, 0.068],
    cloudTint: [0.116, 0.064, 0.078],
    fogColor: 0x793932,
  },
};

// Scale only the 3D pass on large displays. The original map, pointer mapping,
// spell bar and text still use the full canvas. Explicit resolution wins.
export function laptopScale(width: number, height: number, detail=false): number {
  const budget=detail ? 1600*1000 : 1280*720;
  return Math.min(1, Math.sqrt(budget / Math.max(1, width * height)));
}

// Sample half-second draw windows. Ignore startup stalls and background
// tabs. After sustained misses, stay on the conservative tier for this
// renderer so flight never oscillates between resolutions.
export class FlightResolution {
  detail: boolean;
  readonly software: boolean;
  private misses=0;

  constructor(gpu:string) {
    this.software=/swiftshader|llvmpipe|software|softpipe/i.test(gpu);
    this.detail=!this.software && !/mali|adreno|powervr/i.test(gpu);
  }

  observe(fps:number,elapsedMs:number):boolean {
    if(!this.detail || elapsedMs>850) return false;
    this.misses=fps<51 ? this.misses+1 : Math.max(0,this.misses-2);
    if(this.misses<4) return false;
    this.detail=false;
    return true;
  }
}

// Avoid a second compositing pass and readback. The existing laptop world
// target fits this envelope. Only the final HUD composite needs resizing.
export function recordingScale(width: number, height: number): number {
  if (width * height <= 1600 * 900) return 1;
  return Math.min(1600 / width, 900 / height);
}

export function initialQuality(gpu: string): QualityTier {
  return /swiftshader|llvmpipe|software|intel|radeon(?:\(tm\))? (?:graphics|vega|\d+M\b)|apple m\d|mali|adreno/i.test(gpu)
    ? 'laptop' : 'ultra';
}
