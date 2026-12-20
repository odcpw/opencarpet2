import './boot-menu.css';
import { GamepadPoller } from './gamepad';
import { visualPresets } from './quake-console';

type Game = {
  slug: string; ready: boolean; missing_reason?: string;
  manifest?: { window_title: string; description?: string; save_namespace: string; packages: unknown[];
    kind_badge?: string; default_pack?: string; frontend: { hud_profile?: string } };
};
type Choice = { game: string; pack: string; entry: string };
type Catalog = { games: Game[]; packs: { name: string; schema: string }[]; last: Choice; token: string };
type AiMod = { id: string; name: string; policies: { role: string }[] };
const aiTiers = ['Apprentice', 'Sorcerer', 'Archmage'] as const;
const aiPreferenceKey = 'carpet-launcher-ai';

const get = <T extends HTMLElement>(name: string) => document.getElementById(name) as T;
const realms = get('realms'), pack = get<HTMLSelectElement>('pack'), entry = get<HTMLSelectElement>('entry');
const enter = get<HTMLButtonElement>('enter'), notice = get('notice');
const aiOptions = document.createElement('div');
aiOptions.id = 'ai-options';
aiOptions.hidden = true;
const opponents = document.createElement('select'), wingmen = document.createElement('select');
for (const [label, select, id] of [
  ['AI Opponents', opponents, 'ai-opponents'], ['Co-op AI Wingmen', wingmen, 'ai-wingmen'],
] as const) {
  const caption = document.createElement('label');
  caption.htmlFor = select.id = id;
  caption.textContent = label;
  aiOptions.append(caption, select);
}
get('mode').remove();
get('inspector').append(aiOptions);
wingmen.replaceChildren(...['0 (Solo)', '1 Wingman', '2 Wingmen', '3 Wingmen'].map((label, index) =>
  new Option(label, String(index))));
const gamepad = new GamepadPoller();
let catalog: Catalog | null = null;
let aiMods: AiMod[] = [];
let selected = 0;
let pending = false;

async function refresh(restore: boolean): Promise<void> {
  const slug = catalog?.games[selected]?.slug;
  const [result, aiResult] = await Promise.all([
    fetch('/launcher/catalog', {cache: 'no-store'}),
    fetch('/api/boot/catalog', {cache: 'no-store'}).catch(() => null),
  ]);
  if (!result.ok) throw new Error('Game catalog is unavailable');
  catalog = await result.json() as Catalog;
  aiMods = aiResult?.ok ? (await aiResult.json() as { ai_mods: AiMod[] }).ai_mods : [];
  const index = catalog.games.findIndex(row => row.slug === (restore ? catalog?.last.game : slug));
  selected = index < 0 ? Math.max(0, catalog.games.findIndex(row => row.ready)) : index;
  if (restore) entry.value = catalog.last.entry || 'Full intro';
  const saved = restore ? new URLSearchParams(localStorage.getItem(aiPreferenceKey) ?? '') : null;
  const previousOpponent = saved
    ? JSON.stringify([saved.get('ai_mod') ?? '', saved.get('ai_tier') ?? 'classic']) : opponents.value;
  opponents.replaceChildren(new Option('Classic 1995 FSM', JSON.stringify(['', 'classic'])));
  for (const mod of aiMods) {
    if (!mod.policies.some(policy => policy.role === 'rival_wizard' || policy.role === 'both')) continue;
    for (const tier of aiTiers) {
      opponents.add(new Option(`${mod.name} (${tier})`, JSON.stringify([mod.id, tier.toLowerCase()])));
    }
  }
  if ([...opponents.options].some(option => option.value === previousOpponent)) opponents.value = previousOpponent;
  if (saved) wingmen.value = saved.get('wingmen') ?? '0';
  if (!wingmen.value) wingmen.value = '0';
  updateWingmen();
  render(restore ? catalog.last.pack : pack.value);
}

function updateWingmen(): void {
  const [modId] = JSON.parse(opponents.value || '[""]') as [string];
  const mod = aiMods.find(mod => mod.id === (modId || 'neural-wizards'));
  wingmen.disabled = !mod?.policies.some(policy => policy.role === 'coop_wingman' || policy.role === 'both');
  if (wingmen.disabled) wingmen.value = '0';
}

opponents.onchange = updateWingmen;

function render(previousPack?: string): void {
  if (!catalog) return;
  realms.replaceChildren();
  for (const [index, row] of catalog.games.entries()) {
    const button = document.createElement('button');
    button.type = 'button';
    button.setAttribute('aria-pressed', String(index === selected));
    button.append(row.manifest?.window_title ?? row.slug);
    const badge = document.createElement('small');
    badge.textContent = row.ready ? `${row.manifest?.packages.length} worlds · ${row.manifest?.kind_badge ?? 'Game'}` : 'Needs data';
    button.append(badge);
    button.onclick = () => { selected = index; render(); };
    realms.append(button);
    if (index === selected) button.scrollIntoView({block: 'nearest'});
  }
  const row = catalog.games[selected], manifest = row?.manifest;
  aiOptions.hidden = manifest?.frontend.hud_profile !== 'mc2-classic';
  get('realm-title').textContent = manifest?.window_title ?? row?.slug ?? 'No games found';
  get('description').textContent = row?.missing_reason ?? manifest?.description ?? '';
  get('namespace').textContent = manifest ? `Saves · ${manifest.save_namespace}` : '';
  const presets = manifest?.frontend.hud_profile === 'mc2-classic' ?
    [...new Set([...visualPresets.filter(preset => !['upscaled', 'repainted'].includes(preset)),
      ...catalog.packs.map(pack => pack.name)])] : ['classic'];
  pack.replaceChildren(...presets.map(preset => new Option(preset, preset)));
  const preferred = previousPack ?? manifest?.default_pack ?? 'classic';
  pack.value = presets.some(preset => preset === preferred) ? preferred : 'classic';
  enter.disabled = !row?.ready || pending;
}

async function launch(quit = false): Promise<void> {
  if (pending || !catalog) return;
  const game = catalog.games[selected];
  if (!quit && !game?.ready) return;
  pending = true;
  enter.disabled = true;
  notice.textContent = quit ? 'Closing launcher…' : 'Opening realm…';
  try {
    const response = await fetch('/launcher/action', {
      method: 'POST', headers: {'Content-Type': 'application/json', 'X-Launcher-Token': catalog.token},
      body: JSON.stringify(quit ? {quit: true} : {game: game?.slug, pack: pack.value, entry: entry.value}),
    });
    const reply = await response.json();
    if (!response.ok) throw new Error(reply.error);
    if (quit) { notice.textContent = 'Launcher closed'; return; }
    const url = new URL(location.href);
    url.port = String(reply.port);
    url.pathname = '/';
    url.search = '';
    url.searchParams.set('launcher', location.origin);
    if (!aiOptions.hidden) {
      const [mod, tier] = JSON.parse(opponents.value) as [string, string];
      const preferences = new URLSearchParams({ ai_mod: mod, ai_tier: tier, wingmen: wingmen.value });
      localStorage.setItem(aiPreferenceKey, preferences.toString());
      preferences.forEach((value, key) => url.searchParams.set(key, value));
    }
    location.href = url.href;
  } catch (error) {
    notice.textContent = String(error);
    pending = false;
    render(pack.value);
  }
}

function move(delta: number): void {
  if (!catalog) return;
  selected = Math.max(0, Math.min(catalog.games.length - 1, selected + delta));
  render();
}

function cycle(control: HTMLSelectElement, delta: number): void {
  const count = control.options.length;
  if (count) control.selectedIndex = (control.selectedIndex + delta + count) % count;
}

function rescan(): void { void refresh(false).then(() => { notice.textContent = 'Catalog rescanned'; }).catch(error => { notice.textContent = String(error); }); }
enter.onclick = () => void launch();
get('quit').onclick = () => void launch(true);
get('rescan').onclick = rescan;
window.addEventListener('keydown', event => {
  if (event.target instanceof HTMLSelectElement && /^Arrow/.test(event.code)) return;
  switch (event.code) {
    case 'ArrowUp': move(-1); break;
    case 'ArrowDown': move(1); break;
    case 'ArrowLeft': cycle(pack, -1); break;
    case 'ArrowRight': cycle(pack, 1); break;
    case 'Enter': if (!(event.target instanceof HTMLButtonElement)) void launch(); else return; break;
    case 'Escape': void launch(true); break;
    case 'KeyR': rescan(); break;
    default: return;
  }
  event.preventDefault();
});
function poll(): void {
  gamepad.poll();
  const direction = gamepad.direction(true);
  if (direction === 'up') move(-1);
  if (direction === 'down') move(1);
  if (gamepad.pressed('lb') || direction === 'left') cycle(pack, -1);
  if (gamepad.pressed('rb') || direction === 'right') cycle(pack, 1);
  if (gamepad.pressed('x')) cycle(entry, 1);
  if (!aiOptions.hidden && gamepad.pressed('view')) {
    cycle(opponents, 1);
    updateWingmen();
  }
  if (!aiOptions.hidden && !wingmen.disabled && gamepad.pressed('start')) cycle(wingmen, 1);
  if (gamepad.pressed('a')) void launch();
  if (gamepad.pressed('b')) void launch(true);
  if (gamepad.pressed('y')) rescan();
  requestAnimationFrame(poll);
}
void refresh(true).catch(error => { notice.textContent = String(error); });
requestAnimationFrame(poll);
