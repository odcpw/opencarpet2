/** Presentation copy for the original routes in sim-env. The simulation reports
 * all progress, construction requirements and outcomes. */
export const routes = [
  {
    name: 'The Glass Strait',
    biome: 0,
    land: 'Turquoise coast',
    note: 'Follow the stream of amber mana across the shoals. Fly through each sun gate in turn.',
    sky: 0x256bad,
    mist: 0xffe0ae,
    sea: 0x087e94,
    earth: 0xcba977,
    stone: 0x79544a,
  },
  {
    name: 'The Ochre Stair',
    biome: 0,
    land: 'Desert terraces',
    note: 'Raise a castle on the launch terrace. The low pass leads north through the sandstone.',
    sky: 0x4179a5,
    mist: 0xffca83,
    sea: 0x308d88,
    earth: 0xe5ab62,
    stone: 0x993d25,
  },
  {
    name: 'Mirror of the Moon',
    biome: 1,
    land: 'Moonlit channels',
    note: 'Defeat a guardian with Fireball and gather mana in the blue channels. The first one flies straight at you.',
    sky: 0x080e32,
    mist: 0x7773b0,
    sea: 0x245886,
    earth: 0x7c8092,
    stone: 0x594962,
  },
  {
    name: 'The Cinder Vault',
    biome: 3,
    land: 'Obsidian caverns',
    note: 'Build a refuge, then bank under the basalt roof. Keep well above the molten river.',
    sky: 0x120f23,
    mist: 0x773e42,
    sea: 0xe74c0a,
    earth: 0x675561,
    stone: 0x403442,
  },
  {
    name: 'Crown of Ash',
    biome: 2,
    land: 'Volcanic rim',
    note: 'Upgrade your castle, defeat a guardian and gather mana. A rival patrols the far rim.',
    sky: 0x2f173b,
    mist: 0xe77d59,
    sea: 0xef4e0a,
    earth: 0x915545,
    stone: 0x3d283d,
  },
] as const;

export function route(id: number) {
  const entry = routes[id - 1];
  if (!entry) throw new Error('Choose an island from 1 to 5.');
  return entry;
}

export const completionKey = 'five-gates-v1';
export function completion(): number {
  try {
    return Number(localStorage.getItem(completionKey)) & 31;
  } catch {
    return 0;
  }
}
export function complete(id: number): void {
  try {
    localStorage.setItem(completionKey, String(completion() | (1 << (id - 1))));
  } catch {
    /* Private window. */
  }
}
