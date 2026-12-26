import flightGuide from '../../desktop/src/console/flight-guide.txt?raw';
import { primeFlightMaterials } from './tribute/flight-materials';
import { biomeFromMapType } from './tribute/atmosphere';
import { chooseOwner, entries, missionChanges, ownerMultiplayer } from './owner-campaign';
import { speechWave } from './owner-speech';
import { readFrontend } from './original-local-frontend';
import { staticCampaign, demoRoot, playOpening, startOpening, meter, saveData } from './static-campaign';
import { LivingAmbience } from './tribute/living-ambience';
import { FlightMix, installFlightRecorder } from './flight-recorder';
import { MouseCastInput, OriginalStream } from './original-stream';
import * as THREE from 'three';
import { decodeOriginalFrame, ORIGINAL_HEIGHT, ORIGINAL_WIDTH, OriginalSceneHistory, originalInput, markedSpellCycle, markedSpellHand,
  preferenceKeyCode, domCodeToPreferenceKey, PREFERENCE_KEY_SLOTS, DEFAULT_PREFERENCE_KEYS,
  sourceMenuKeys, sourceMapKey, sourceKeyChoices, sourceAudioShortcut, sourceDisplayShortcut, sourceViewportShortcut, mapGestureAdmitted, MapMouseChord,
  type OriginalFrame, type IndexedBlendTables } from './original-adapter';
import { OriginalHud, type OriginalHudState, type SorcererWorldLabel, type SpellMenu } from './original-hud';
import { SpellGuide } from './spell-guide';
import { decodeRenderPublication } from './render-publication';
import { decodeWorldFrame, decodeTerrain, splitWorldPublication, projectWorldLabelAnchor, type WorldFrame } from './original-world-data';
import { AssetProgressTracker, loadVisualPack, type AssetProgressSnapshot } from './original-art-pack';
import { OriginalWorldRenderer } from './original-world-renderer';
import { ModernWorldRenderer } from './modern-world-renderer';
import type { VoxelProjection } from './original-voxels';
import { type FlightArtLoader, TributeWorldRenderer } from './tribute/tribute-world-renderer';
import { decodeModernFrame } from './modern-runtime';
import { OriginalMediaPlayer, type MediaReply, type MediaAudioSettings } from './original-media';
import { OriginalCampaignArt, type CampaignAtlasState } from './original-campaign-art';
import { OriginalGameplayAudio, type GameplayVoice } from './original-audio';
import { OriginalSpeech, type ObjectiveSpeechCue } from './original-speech';
import { scoreFormat, OriginalCampaignMusic, type CampaignMusicState } from './original-music';
import { OriginalStartupMenu } from './original-startup-menu';
import { type FeedbackContext, installFeedbackHotkey, missionName, openFeedbackModal } from './feedback';
import { QuakeConsole, normalizeVisualPreset, type AspectMode, type ConsoleMissionEntry, type ConsoleReply, type QuakeConsoleHooks, type ScaleMode, type VisualPreset } from './quake-console';
import { createLocalGameClient } from './original-local-client';
import { FlightInput } from './flight-input';
import { GamepadPoller, gamepadMenu } from './gamepad';
import { NativeFrontend, type NativeFrontendReply } from './native-frontend';
import { SmartPingController, pingOrders, type PingContext, type PingInput, type PingTarget, type SmartPing, type SquadOrder } from './smart-ping';

// The room can build a scene from immutable artwork before the match.
// Input, streaming and slot assignment all wait for the host's launch.
const roomFrame = window.frameElement as HTMLIFrameElement | null;
let roomScene: {
  token: string;
  scene: Promise<TributeWorldRenderer | undefined>;
  hud: Promise<OriginalHud | undefined>;
} | undefined;
if (roomFrame?.dataset.preview && location.pathname === '/mc2/') {
  const token = roomFrame.dataset.preview;
  // The renderer rechecks the biome against the downloaded world manifest.
  const mapType = Number(roomFrame.dataset.mapType);
  if (Number.isInteger(mapType)) primeFlightMaterials(biomeFromMapType(mapType));
  const scene = TributeWorldRenderer.load(document.querySelector<HTMLCanvasElement>('#original')!,
    '/original-api', false, undefined, roomFrame.dataset.visualPack === 'true' ? flightArt() : undefined,
    undefined, undefined, token).catch(() => undefined);
  const hud = OriginalHud.load('/original-api', undefined, token).catch(() => undefined);
  roomScene = {token, scene, hud};
  // A slow module download can finish after the parent assigned this slot.
  if (!roomFrame.dataset.flightUrl)
    await new Promise<void>(resolve => roomFrame.addEventListener('enter-flight', () => resolve(), { once: true }));
  window.history.replaceState(null, '', roomFrame.dataset.flightUrl!);
  for (const key of ['preview', 'flightUrl', 'visualPack', 'mapType']) delete roomFrame.dataset[key];
}

const API = '/original-api';
const launchParams = new URLSearchParams(location.search);
const localRuntime = staticCampaign || launchParams.get('runtime') === 'wasm';
const hubCampaign = !localRuntime && (location.pathname === '/mc2/' || location.pathname === '/mc2');
const coopCode = launchParams.get('coop');
const soloLaunch = launchParams.get('solo') === '1' || launchParams.get('solo') === 'true';
const soloMap = launchParams.get('map');
const soloWingmenParam = launchParams.get('wingmen');
const soloWingmen = soloWingmenParam !== null && Number.isInteger(Number(soloWingmenParam))
  ? Math.max(0, Math.min(3, Number(soloWingmenParam))) : 0;
const coopSlotRaw = launchParams.get('slot');
const coopSlot = coopCode !== null || coopSlotRaw !== null
  ? (coopSlotRaw !== null ? Number(coopSlotRaw) : (coopCode?.toUpperCase() === 'SOLO' ? 0 : null))
  : null;
const hasCoopSlot = coopSlot !== null && Number.isInteger(coopSlot) && coopSlot >= 0 && coopSlot < 4;
const isCoop = hasCoopSlot || soloLaunch;
const isSoloLaunch = soloLaunch || coopCode?.toUpperCase() === 'SOLO';
const launchedFromHub = isCoop || location.pathname.startsWith('/mc2/') || location.pathname === '/mc2' || (() => {
  if (!document.referrer) return false;
  try {
    const ref = new URL(document.referrer);
    return ref.origin === location.origin && (ref.pathname === '/' || ref.pathname === '/index.html');
  } catch { return false; }
})();
const routing = new URLSearchParams();
if (hasCoopSlot) routing.set('slot', String(coopSlot));
if (launchParams.has('sid')) routing.set('sid', launchParams.get('sid')!);
const slotSuffix = (sep: '?' | '&'): string => routing.size ? sep + routing : '';
const launcherOrigin = launchParams.get('launcher');
if (launcherOrigin) {
  const launcher = new URL(launcherOrigin, location.href);
  if (launcher.hostname === location.hostname && launcher.protocol === location.protocol)
    sessionStorage.setItem('carpet-launcher', launcher.origin);
}
const owner = staticCampaign && launchParams.has('folder') ? await chooseOwner() : undefined;

const worldStateDecoder = new TextDecoder('utf-8', { fatal: true });
const rawVisualMode = launchParams.get('visual') ?? (hubCampaign || staticCampaign ? 'tribute' : null);
const visualMode = rawVisualMode ? (normalizeVisualPreset(rawVisualMode) ?? rawVisualMode) : 'repainted';
const voxelRequested = visualMode === 'voxel';
const indexedRequested = !staticCampaign && (visualMode === 'original' || visualMode === 'classic');
let artMode: 'upscaled' | 'repainted' | undefined = visualMode === 'upscaled' || visualMode === 'repainted' ? visualMode : undefined;
let tributeRequested = visualMode === 'tribute';
let preparedArt: { mission: number; files: Map<string, ArrayBuffer> } | undefined;
const localGame = localRuntime ? createLocalGameClient(staticCampaign ? demoRoot + '/' : undefined, owner,
  staticCampaign ? {
    living: () => tributeRequested || voxelRequested,
    storageStatus: state => {
      const warning = element('storage-warning');
      warning.hidden = state === 'saved';
      element('storage-retry').hidden = state !== 'failed';
      element('storage-retry').removeAttribute('disabled');
      element('storage-message').textContent = state === 'failed'
        ? 'Changes are only in this tab. Free some space and retry before closing.'
        : 'Browser storage unavailable. Saves will last for this tab only.';
    },
    plan: () => {
      return {
        living: tributeRequested || voxelRequested,
        sizes: JSON.parse(document.getElementById('campaign-sizes')?.textContent || '{}'),
        saveData: saveData(),
      };
    },
    progress: transfer => meter?.progress(transfer),
    art: art => { preparedArt = { mission: art.mission, files: new Map(art.files) }; },
  } : undefined) : undefined;
const gameRequest = localGame?.request ?? fetch;
document.getElementById('storage-retry')?.addEventListener('click', event => {
  (event.currentTarget as HTMLButtonElement).disabled = true;
  localGame?.retryStorage();
});
let livingHud = tributeRequested && launchParams.get('hud') !== 'classic';
document.body.toggleAttribute('data-living-hud', livingHud);
const modernRequested = !localRuntime && visualMode === 'modern';
let activeVisualPreset: VisualPreset = voxelRequested ? 'voxel' : modernRequested ? 'modern' : tributeRequested ? 'tribute' : artMode ?? (indexedRequested ? 'classic' : 'indexed');
document.body.dataset.presentation = voxelRequested ? 'voxel' : modernRequested ? 'modern' : tributeRequested ? 'tribute' : artMode ?? 'original';
const defaultAspect: AspectMode = indexedRequested || visualMode === 'indexed' ? '4:3' : 'wide';
const readStoredAspect = (): AspectMode => {
  const param = launchParams.get('aspect')?.trim().toLowerCase();
  if (param === '4:3' || param === 'classic') return '4:3';
  if (param === 'wide' || param === '16:9' || param === 'widescreen') return 'wide';
  try {
    const saved = localStorage.getItem('mc2-aspect');
    if (saved === '4:3' || saved === 'wide') return saved;
  } catch {}
  return defaultAspect;
};
const readStoredScale = (): ScaleMode => {
  const param = launchParams.get('scale')?.trim().toLowerCase();
  if (param === 'auto' || param === '1' || param === '1.5' || param === '2') return param;
  try {
    const saved = localStorage.getItem('mc2-scale');
    if (saved === 'auto' || saved === '1' || saved === '1.5' || saved === '2') return saved;
  } catch {}
  return 'auto';
};
let aspectMode: AspectMode = readStoredAspect();
let scaleMode: ScaleMode = readStoredScale();
const applyAspectMode = (next: AspectMode, persist = true): void => {
  aspectMode = next;
  document.body.dataset.aspect = next;
  if (persist) { try { localStorage.setItem('mc2-aspect', next); } catch {} }
};
const applyScaleMode = (next: ScaleMode, persist = true): void => {
  scaleMode = next;
  if (persist) { try { localStorage.setItem('mc2-scale', next); } catch {} }
  if (display && isGeometryDisplay(display)) {
    display.setResolutionScale(next === 'auto' ? 'auto' : Number(next));
  }
};
applyAspectMode(aspectMode, false);
const DISPLAY_WIDTH = 640, DISPLAY_HEIGHT = 480;
const legacyStage = document.getElementById('legacy-stage') as HTMLTemplateElement;
const legacyPage = document.getElementById('legacy-page') as HTMLTemplateElement;
const element = <T extends HTMLElement>(id: string): T => {
  const found = document.getElementById(id) ?? legacyStage.content.getElementById(id) ?? legacyPage.content.getElementById(id);
  if (!found) throw new Error(`Missing game control: ${id}`);
  return found as T;
};
const canvas = element<HTMLCanvasElement>('original');
const bootOverlay = element('boot-overlay');
const bootTitle = element('boot-title');
const bootStatus = element('boot-status');
const bootFill = element('boot-fill');
const bootMeta = element('boot-meta');
const fmtMb = (bytes: number): string => `${(bytes / 1048576).toFixed(1)} MB`;
const showBootLoading = (title: string, status: string, pct = 10, meta = ''): void => {
  bootOverlay.hidden = false;
  bootTitle.textContent = title;
  bootStatus.textContent = status;
  bootFill.style.width = `${Math.max(4, Math.min(100, Math.round(pct)))}%`;
  bootMeta.textContent = meta;
};
const updateBootProgress = (title: string, snap: AssetProgressSnapshot): void => {
  const pct = snap.totalBytes > 0 ? Math.min(99, (snap.loadedBytes / snap.totalBytes) * 100) : 15;
  const loadedWire = snap.totalBytes > 0 ? (snap.loadedBytes / snap.totalBytes) * snap.wireBytes : snap.loadedBytes;
  const meta = snap.wireBytes > 0
    ? `Transfer ${fmtMb(loadedWire)} / ${fmtMb(snap.wireBytes)} (${Math.round(pct)}%) · ${fmtMb(snap.totalBytes)} unpacked`
    : 'Preparing assets…';
  showBootLoading(title, snap.stage, pct, meta);
};
const hideBootLoading = (): void => { meter?.hide(); bootOverlay.hidden = true; };
const spellCursor = element('spell-cursor');
const spellGuide = new SpellGuide(element('spell-guide'));
const curtain = element('curtain'), message = element('message');
const saveLoading = element('save-loading');
const playButton = element<HTMLButtonElement>('play'), pauseButton = element<HTMLButtonElement>('pause');
const speechButton = element<HTMLButtonElement>('speech');
const menuButton = element<HTMLButtonElement>('menu');
const settingsDialog = element<HTMLDialogElement>('settings-dialog');
const settingsForm = element<HTMLFormElement>('settings-form');
const missionPicker = element<HTMLSelectElement>('campaign-level');
const campaignAtlas = element('campaign-atlas');
const campaignArt = new OriginalCampaignArt(API, campaignAtlas, element('campaign-portals'),
  element('campaign-mission-title'), element('campaign-briefing'), id => {
    if (busy || campaignPhase !== 'mission_select') return;
    missionPicker.value = id;
    campaignArt.select(id);
  });
const startupMenu = new OriginalStartupMenu(API, element<HTMLCanvasElement>('og-startup-canvas'), action => {
  if (action === 'campaign') element<HTMLButtonElement>('campaign-continue').click();
  else if (action === 'load') {
    const slots = element<HTMLButtonElement>('slots');
    if (!slots.hidden) slots.click(); else element<HTMLButtonElement>('load').click();
  } else if (action === 'save') {
    const slots = element<HTMLButtonElement>('slots');
    if (!slots.hidden) slots.click(); else element<HTMLButtonElement>('save').click();
  } else if (action === 'intro') element<HTMLButtonElement>('campaign-intro').click();
  else if (action === 'settings') element<HTMLButtonElement>('settings').click();
});
let campaignArtLoad: Promise<void> | undefined;
let atlasState: CampaignAtlasState | null = null;
function loadCampaignArt(): Promise<void> {
  campaignArtLoad ??= campaignArt.load().catch(error => {
    campaignArtLoad = undefined;
    throw error;
  });
  return campaignArtLoad;
}
const slotsDialog = element<HTMLDialogElement>('slots-dialog');
const slotsList = element('slots-list');
const keys = new Set<string>();
// Menu modifiers survive a menu command's flight-input clear, but are cleared
// at the focus/pause boundary and must then be physically pressed again.
const heldMenuKeys = new Set<string>();
const padCasts = new MouseCastInput();
const mouseCasts = new MouseCastInput();
const landscapeInput = () => activeVisualPreset === 'repainted' || activeVisualPreset === 'tribute';
const automationInput = launchParams.has('automation');
const mapMouseChord = new MapMouseChord();
const consumedCycleButtons = new Set<number>();
let spellPointerPress: { id: number; button: number; touch: boolean } | null = null;
let lastSpellPointerRelease: { x: number; y: number; time: number } | null = null;
let spellControlHeld = false;
// Keep the menu cursor in canvas space so it stays in bounds on resize.
let spellCursorX = .5, spellCursorY = .885;
let touchSpellMenuOpen = false;
let lastSpellClose = -Infinity;
let configuredMapCode: string | null = null;
let configuredKeys: readonly (string | null)[] = [];
let configuredNames: readonly string[] = [];
// Each multiplayer seat owns its input. Never write a guest's choice to the
// host profile or let a host preference replace it on each frame.
const deviceMouse = isCoop || (localRuntime && !staticCampaign);
let invertMouse = false;
if (deviceMouse) {
  try { invertMouse = localStorage.getItem('mc2-invert-mouse') === 'true'; } catch {}
}
let mouseSensitivity = 100;
let draftKeys: string[] = [...DEFAULT_PREFERENCE_KEYS];
let capturingKeySlot: number | null = null;
let spellCloseOnRelease = false;
declare const __FLIGHT_INPUT_WASM__: string;
const flightMouse = new FlightInput(new WebAssembly.Module(
  Uint8Array.from(atob(__FLIGHT_INPUT_WASM__), c => c.charCodeAt(0))));
let lowFlightResolution = false;
let assistanceSequence: number | undefined;
function steer(dx: number, dy: number): void {
  if (flightMouse.motion(dx, dy, mouseSensitivity, lowFlightResolution)) requestInputFlush();
}
let queuedCasts = 0, queuedRecovery = false, queuedFullStops = 0;
let removeCastleStage = false;
let surrenderPlayer = false;
let started = false, playing = false, busy = false, inputBusy = false, inputFlushQueued = false;
let inputFlushTimer: number | null = null;
let controlsPending = 0;
let spellMutationPending = false;
let informationPending = false, informationHeld = false;
let inputSequence = 0, controlVersion = 0;
let connected = false;
let leavingPage = false;
let polling = false;
let lastFrame: OriginalFrame | WorldFrame | null = null;
let terrainIdentity = '';
const emptyScene = new Uint8Array(64000), hudCoverage = new Uint8Array(640 * 480);
let tables: IndexedBlendTables | undefined;
let hud: OriginalHud;
let spellMenu: SpellMenu | null = null;
let spellFocus: 'grid' | 'left' | 'right' | null = null;
const freePointer = { clientX: NaN, clientY: NaN };
let nativeMenus = { map_open: false, spells_open: false, player_information_open: false };
let abandonOpen = false;
let localAbandonOpen = false;
let hasSave = false;
let hasSaveSlots = false;
const isAbandonVisible = (): boolean => abandonOpen || localAbandonOpen;
let hoveredSlot = 0, hoveredTier = 0, intentionalUnlock = false;
let touchHand: 'left' | 'right' = 'left';
let lastHudState: OriginalHudState | null = null;
let inspectedExit: number | null = null;
let mapHasExit = false;
let inspectionGeneration = '';
let currentLevelName = 'Level 1';
let loadedLevelId: string | null = null;
let campaignPhase: string | null = null;
let loadedAssetRevision: number | undefined;

// Local lifecycle signals only. The hosted demo can listen without polling the
// renderer, exporting frame data or installing any network code in the player.
const demoFlight = staticCampaign && !launchParams.has('folder');
const roomFlight = hubCampaign && hasCoopSlot ? window.frameElement : null;
let flightMission = 0;
let presentedRevision: number | null = null;
let completedFlight = false;
let lastDiagnosticPhase: string | undefined;

function flightEvent(solo: string, room: string): void {
  if (demoFlight) window.dispatchEvent(new CustomEvent('carpet-play', {detail: solo}));
  else roomFlight?.dispatchEvent(new CustomEvent('carpet-play', {detail: room, bubbles: true}));
}
let campaignMedia: OriginalMediaPlayer | null = null;
let nativeMode = false;
const nativeCanvas = element<HTMLCanvasElement>('native-menu');
const enterMissionKey = 'mc2-browser-enter-mission';
const history = new OriginalSceneHistory();
const flightMix = tributeRequested ? new FlightMix() : undefined;
let ambience = tributeRequested ? new LivingAmbience() : undefined;
const gameplayAudio = new OriginalGameplayAudio(API, row => {
  void post('/control', { action: 'audio_complete', generation: row.generation,
    voice: row.voice, event_sequence: row.sequence }).catch(error => console.error('Gameplay voice completion:', error));
}, undefined, flightMix?.output, () => {
  ambience?.stop();
  if(display instanceof TributeWorldRenderer)display.spellAudio(null);
}, gameRequest);
let cachedMissions: ConsoleMissionEntry[] = [];
const pingAliases = { escort: 'escort', gather: 'gather_mana', attack: 'attack_target', defend: 'defend_castle' } as const;
const aiCommands = ['bug', 'feedback', 'aspect wide', 'aspect 4:3', 'scale auto', 'scale 1', 'scale 1.5', 'scale 2', 'status', 'ai_status', ...Object.keys(pingAliases).map(order => `ping ${order}`)];

const pingHud = document.createElement('div');
pingHud.id = 'smart-ping-hud';
const pingWheel = document.createElement('div');
pingWheel.className = 'ping-wheel';
pingWheel.hidden = true;
pingWheel.setAttribute('aria-label', 'Wingman orders');
const pingChoices = new Map<SquadOrder, HTMLElement>();
for (const [order, { direction, label, icon }] of Object.entries(pingOrders)) {
  const choice = document.createElement('div');
  choice.dataset.direction = direction;
  choice.textContent = `${icon}  ${label}`;
  pingWheel.append(choice);
  pingChoices.set(order as SquadOrder, choice);
}
const pingBanner = document.createElement('div');
pingBanner.className = 'ping-banner';
pingBanner.setAttribute('role', 'status');
const coopPill = document.createElement('div');
coopPill.id = 'coop-status-pill';
coopPill.className = 'coop-pill';
coopPill.hidden = true;
pingHud.append(pingWheel, pingBanner, coopPill);
element('stage').append(pingHud);
const pingStyle = document.createElement('style');
pingStyle.textContent = `
  #smart-ping-hud { position:absolute; inset:0; z-index:5; pointer-events:none; color:#ffe8b2;
    font:600 clamp(12px, 1.65vw, 17px)/1.2 Georgia,serif; text-shadow:0 1px 3px #160c03; }
  #smart-ping-hud .coop-pill { position:absolute; top:max(10px,env(safe-area-inset-top));
    left:max(12px,env(safe-area-inset-left)); background:#24180cd9; border:1px solid #c99e58aa;
    border-radius:4px; padding:.3em .7em; font:600 12px/1.25 system-ui,sans-serif;
    letter-spacing:.03em; color:#f7e2b2; box-shadow:0 2px 10px #00000080; }
  #smart-ping-hud .coop-pill[hidden] { display:none; }
  #smart-ping-hud .ping-wheel { position:absolute; left:50%; top:50%; transform:translate(-50%,-50%);
    width:min(90%,340px); height:min(64%,228px); border-radius:50%;
    border:1px solid #c99e58aa; box-shadow:inset 0 0 28px #cb9d5033,0 0 24px #140b03aa;
    background:radial-gradient(ellipse,#b48b4f44,#382713e8 72%); display:grid;
    grid-template:repeat(3,1fr)/repeat(3,1fr); align-items:center; justify-items:center; }
  #smart-ping-hud .ping-wheel[hidden] { display:none; }
  #smart-ping-hud .ping-wheel::after { content:'◆'; grid-area:2/2; color:#ffce67; }
  #smart-ping-hud .ping-wheel div { padding:.4em .5em; text-align:center; border:1px solid transparent; }
  #smart-ping-hud [data-direction="up"] { grid-area:1/2; }
  #smart-ping-hud [data-direction="down"] { grid-area:3/2; }
  #smart-ping-hud [data-direction="left"] { grid-area:2/1; margin-left:.65em; }
  #smart-ping-hud [data-direction="right"] { grid-area:2/3; margin-right:.65em; }
  #smart-ping-hud .ping-wheel div[data-selected] { color:#fff2ca; background:#9f692acc; border-color:#e3b96d;
    border-radius:4px; box-shadow:0 0 12px #d19a4870; }
  #smart-ping-hud .ping-banner { position:absolute; top:18%; left:50%; transform:translateX(-50%);
    opacity:0; background:#352111ed; border:1px solid #d5a357; border-radius:4px; padding:.55em .85em;
    width:max-content; max-width:94%; text-align:center; letter-spacing:.075em; box-shadow:0 0 18px #db9d557d; }
`;
document.head.append(pingStyle);

let pingScene: { session: string; context: PingContext; player: PingTarget } | null = null;
let lastLocalPing: SmartPing | null = null;
let pingMouseX = 0, pingMouseY = 0;
let pingBannerAnimation: Animation | undefined;
const smartPing = new SmartPingController(ping => {
  if (!pingScene || !hasSquadAllies()) return;
  const { session } = pingScene;
  void forwardPing(ping, session).catch(error => {
    if (session === pingScene?.session) showPingBanner(`Wingman order could not be recorded · ${String(error)}`);
  });
  showPingOrder(ping.order);
}, selection => {
  if (pingWheel.hidden && selection !== null) {
    pingMouseX = 0; pingMouseY = 0;
    flightMouse.clear();
  }
  pingWheel.hidden = selection === null;
  for (const [order, choice] of pingChoices) choice.toggleAttribute('data-selected', order === selection);
});

function showPingBanner(text: string): void {
  pingBanner.textContent = text;
  pingBannerAnimation?.cancel();
  pingBannerAnimation = pingBanner.animate([
    { opacity: 1 }, { opacity: 1, offset: .68 }, { opacity: 0 },
  ], { duration: 1600, easing: 'ease-out' });
}

function showPingOrder(order: SquadOrder): void {
  const { icon, label } = pingOrders[order];
  showPingBanner(`${icon}  WINGMAN ORDER: ${label.toUpperCase()}`);
}

async function forwardPing(ping: SmartPing, session: string): Promise<void> {
  if (localRuntime) lastLocalPing = ping;
  else await post('/control', { action: 'squad_ping', ping, session });
}

function hasSquadAllies(): boolean {
  if (activeCoop?.mode === 'pvp') return false;
  if (isCoop || (latestFeedbackStatus?.ai?.wingmen ?? 0) > 0) return true;
  if (!activeCoop) return false;
  const humans = activeCoop.human_count ?? activeCoop.player_count;
  const wingmen = activeCoop.wingmen ?? Math.max(0, activeCoop.player_count - humans);
  return humans > 1 || wingmen > 0;
}

function canSmartPing(): boolean {
  return hasSquadAllies() && playing && !busy && !isAbandonVisible() && !nativeMenus.map_open && !nativeMenus.spells_open &&
    !spellControlHeld && !touchSpellMenuOpen && !gamepad.held('x') && !quakeConsole.isOpen() && pingScene !== null;
}

function finishSmartPing(input: PingInput, now: number): void {
  if (!smartPing.isHeld(input)) return;
  if (pingScene && canSmartPing()) smartPing.release(input, now, pingScene.context, pingScene.player);
  else smartPing.cancel();
}

let latestFeedbackStatus: BridgeStatus | null = null;
let feedbackStatusRefresh: Promise<BridgeStatus | null> | null = null;
let lastFeedbackError: string | null = null;
let lastFeedbackLevel: string | null = null;
let lastFeedbackPhase: string | null = null;
let lastFeedbackTick: bigint | null = null;

function rememberFeedbackMission(level: unknown, phase: unknown): void {
  if (typeof level === 'string' && level) lastFeedbackLevel = level;
  if (typeof phase === 'string' && phase) lastFeedbackPhase = phase;
}

function refreshFeedbackStatus(): Promise<BridgeStatus | null> {
  feedbackStatusRefresh ??= readStatus(1500).catch(() => null).finally(() => { feedbackStatusRefresh = null; });
  return feedbackStatusRefresh;
}

function feedbackContext(): FeedbackContext {
  const coop = activeCoop ?? latestFeedbackStatus?.coop;
  return {
    runtime: localRuntime ? 'WASM' : hubCampaign ? 'Hosted' : 'Local server',
    mode: isSoloLaunch ? 'Solo' : coop?.mode === 'pvp' ? 'PvP' : hasCoopSlot ? 'Co-op'
      : staticCampaign && !owner ? 'Demo' : 'Campaign',
    level: lastFeedbackLevel,
    phase: lastFeedbackPhase,
    tick: lastFeedbackTick,
    visual: activeVisualPreset,
    players: coop?.human_count ?? coop?.player_count,
    error: Boolean(lastFeedbackError || latestFeedbackStatus?.error),
  };
}
let restoreNativeAfterFeedback = false;
function captureOriginalScreenshot(): HTMLCanvasElement | null {
  try {
    const hasNativeMenu = !nativeCanvas.hidden && nativeCanvas.width > 0 && nativeCanvas.height > 0;
    let hasGameFrame = false;
    if (display && canvas.width > 0 && canvas.height > 0) {
      try {
        hasGameFrame = display.renderNow();
      } catch {
        hasGameFrame = false;
      }
    }
    if (!hasGameFrame && !hasNativeMenu) return null;

    // Bound both dimensions, including portrait displays, before encoding PNG.
    let outW: number;
    let outH: number;
    if (hasGameFrame) {
      const scale = Math.min(1, 1600 / Math.max(canvas.width, canvas.height));
      outW = Math.max(1, Math.round(canvas.width * scale));
      outH = Math.max(1, Math.round(canvas.height * scale));
    } else {
      outW = nativeCanvas.width;
      outH = nativeCanvas.height;
    }

    const out = document.createElement('canvas');
    out.width = outW;
    out.height = outH;
    const ctx = out.getContext('2d');
    if (!ctx) return null;
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, outW, outH);

    if (hasGameFrame) {
      ctx.drawImage(canvas, 0, 0, outW, outH);
    }

    if (hasNativeMenu) {
      const menuAspect = nativeCanvas.width / nativeCanvas.height;
      const outAspect = outW / outH;
      let drawW = outW;
      let drawH = outH;
      if (outAspect > menuAspect) {
        drawH = outH;
        drawW = Math.round(outH * menuAspect);
      } else {
        drawW = outW;
        drawH = Math.round(outW / menuAspect);
      }
      const dx = Math.round((outW - drawW) / 2);
      const dy = Math.round((outH - drawH) / 2);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(nativeCanvas, dx, dy, drawW, drawH);
    }

    return out;
  } catch {
    return null;
  }
}
const feedbackOptions = {
  captureScreenshot: captureOriginalScreenshot,
  onOpen: () => {
    clearInput(); clearMenuKeys(); intentionalUnlock = document.pointerLockElement === canvas;
    if (quakeConsole.isOpen()) quakeConsole.toggle(false);
    restoreNativeAfterFeedback = nativeFrontend.isActive();
    if (restoreNativeAfterFeedback) nativeFrontend.hide();
  },
  onClose: () => {
    if (!restoreNativeAfterFeedback) return;
    restoreNativeAfterFeedback = false;
    if (lastFeedbackError !== null) nativeFrontend.error(latestFeedbackStatus?.error || lastFeedbackError, staticCampaign);
    else nativeFrontend.show();
  },
};
installFeedbackHotkey(feedbackContext, feedbackOptions);
const consoleAiCommand: QuakeConsoleHooks['command'] = async request => {
  const execute = request.operation === 'execute';
  const words = execute ? request.line.trim().toLowerCase().split(/\s+/) : [];
  if (execute && (words[0] === 'bug' || words[0] === 'feedback')) {
    const description = request.line.trim().replace(/^\S+\s*/, '');
    openFeedbackModal(feedbackContext(), { ...feedbackOptions, description });
    return { message: 'Review the draft on GitHub to file it.' };
  }
  if (execute && words[0] === 'aspect') {
    const arg = words[1];
    if (!arg) return { message: `Aspect ratio: ${aspectMode === 'wide' ? 'Widescreen (Hor+)' : '4:3 Classic'} · Usage: aspect wide|4:3` };
    if (arg === 'wide' || arg === '16:9' || arg === 'widescreen') {
      applyAspectMode('wide');
      quakeConsole.syncActiveButtons();
      return { message: 'Display aspect set to Widescreen (Hor+ 3D, unstretched centered HUD).' };
    }
    if (arg === '4:3' || arg === 'classic' || arg === '43') {
      applyAspectMode('4:3');
      quakeConsole.syncActiveButtons();
      return { message: 'Display aspect set to 4:3 Classic (pillarboxed).' };
    }
    throw new Error('Usage: aspect wide|4:3');
  }
  if (execute && (words[0] === 'scale' || words[0] === 'res' || words[0] === 'resolution')) {
    const arg = words[1];
    if (!arg) return { message: `Resolution scale: ${scaleMode} · Usage: scale auto|1|1.5|2` };
    if (arg === 'auto' || arg === 'best') {
      applyScaleMode('auto');
      quakeConsole.syncActiveButtons();
      return { message: 'Resolution scale set to Auto (best native HiDPI up to 2×).' };
    }
    if (arg === '1' || arg === '1x' || arg === '1.5' || arg === '1.5x' || arg === '2' || arg === '2x') {
      const normalized = arg.replace(/x$/, '') as ScaleMode;
      applyScaleMode(normalized);
      quakeConsole.syncActiveButtons();
      return { message: `Resolution scale set to ${normalized}×.` };
    }
    throw new Error('Usage: scale auto|1|1.5|2');
  }
  if (execute && words[0] === 'visual' && words[1]) {
    const normalized = normalizeVisualPreset(words[1]);
    if (normalized) return { action: 'visual', value: normalized, message: `Switching graphics to ${normalized}…` };
  }
  if (words.length === 1 && (words[0] === 'status' || words[0] === 'ai_status')) {
    const statusSnap = await readStatus();
    const ai = statusSnap.ai;
    const liveWingmen = statusSnap.coop?.wingmen ?? 0;
    const badge = ai?.mod ? `${ai.mod.name} v${ai.mod.version}` : 'Classic 1995 FSM';
    const opponent = ai?.tier && ai.tier !== 'classic' ? `${ai.mod?.name ?? 'Neural Wizards'} (${ai.tier})` : 'Classic 1995 FSM';
    const policies = ai?.mod?.policies.map(policy => `${policy.path} (${policy.role})`).join(', ');
    const order = ai?.ping ?? lastLocalPing;
    return { message: [
      `AI [${badge}]  ${opponent}  |  ${liveWingmen || (ai?.wingmen ?? 0)} wingmen`,
      ...(policies ? [`Policies  ${policies}`] : []),
      ...(liveWingmen > 0 ? [`Live 30 Hz AI Wingmen active  ${liveWingmen}`] :
        (ai && (ai.tier !== 'classic' || ai.wingmen > 0) ? ['Campaign AI running  Classic 1995 FSM  |  0 wingmen'] : [])),
      ...(order ? [`Last wingman order  ${pingOrders[order.order].label}  (${order.targetX}, ${order.targetY})`] : []),
    ].join(' · ') };
  }
  if (words[0] === 'ping') {
    const alias = words[1];
    if (words.length !== 2 || !alias || !Object.hasOwn(pingAliases, alias)) throw new Error('Usage: ping escort|gather|attack|defend');
    if (!pingScene || campaignPhase) throw new Error('Enter a campaign mission to issue a wingman order');
    const order = pingAliases[alias as keyof typeof pingAliases];
    const target = order === 'escort' ? pingScene.player : pingScene.context;
    await forwardPing({ order, targetX: target.targetX, targetY: target.targetY }, pingScene.session);
    showPingOrder(order);
    return { message: `Wingman order recorded  ${pingOrders[order].label}  (${target.targetX}, ${target.targetY})` };
  }
  if (isCoop && !isSoloLaunch) {
    // Keep help and completion local too. A shared pilot has no debug session.
    const available = ['help', 'clear', 'fps', 'visual classic', 'visual repainted', 'visual living',
      ...aiCommands.filter(command => activeCoop?.mode !== 'pvp' || !command.startsWith('ping '))];
    if (request.operation === 'complete') {
      return { matches: available.filter(command => command.startsWith(request.prefix.trimStart().toLowerCase())) };
    }
    if (words.length === 1 && words[0] === 'help') return { message: available.join(' · ') };
    if (words.length === 1 && (words[0] === 'clear' || words[0] === 'fps')) return { action: words[0] };
    throw new Error('Command unavailable in multiplayer. Type help for commands.');
  }
  const reply = (await post('/control', {action: 'debug_command', request})).console as ConsoleReply;
  if (request.operation === 'complete') {
    const prefix = request.prefix.trimStart().toLowerCase();
    return { ...reply, matches: [...new Set([...(reply.matches ?? []), ...aiCommands.filter(command => command.startsWith(prefix))])] };
  }
  return words.length === 1 && words[0] === 'help' ? { ...reply, message: `${reply.message ?? ''} · ${aiCommands.join(' · ')}` } : reply;
};

const quakeConsole = new QuakeConsole({
  multiplayer: isCoop && !isSoloLaunch,
  // Only the typed map command needs the mission directory.
  getMissions: async () => {
    if (cachedMissions.length) return cachedMissions;
    if (staticCampaign) return [];
    const data = await fetch(API + '/frontend-art').then(r => r.ok ? r.json() : null).catch(() => null) as
      { missions?: { level_id: string; name: string }[] } | null;
    cachedMissions = data?.missions?.map((m, i) => ({ index: i + 1, level_id: m.level_id, label: m.name || levelName(m.level_id) })) ??
      [...missionPicker.options].map((opt, i) => ({ index: i + 1, level_id: opt.value, label: opt.textContent || opt.value }));
    return cachedMissions;
  },
  command: consoleAiCommand,
  warpToLevel: async levelId => {
    await recorder?.finish();
    if (localRuntime) throw new Error('Choose an available mission on the campaign map.');
    await post('/control', {action: 'debug_warp', level_id: levelId});
    location.reload();
  },
  setVisual: async mode => {
    if (isCoop && mode === 'voxel') throw new Error('Voxel terrain is only available in solo flight.');
    await recorder?.finish();
    if (landscapeInput()) clearInput();
    if (staticCampaign) {
      await changeCampaignLook(mode);
      return;
    }
    // Hosted players share one geometry stream. A visual preference must never
    // switch the server renderer for the other pilots.
    if (!localRuntime && !isCoop) {
      controlsPending++; busy = true; controlVersion++;
      try { await post('/control', {action: 'visual_preset', preset: mode}); }
      finally { controlsPending--; busy = controlsPending > 0; }
    }
    leavingPage = true;
    const next = new URL(location.href);
    next.searchParams.set('visual', mode);
    location.href = next.href;
  },
  guide: flightGuide,
  mouse: {
    inverted: () => invertMouse,
    async setInverted(value) {
      if (deviceMouse) {
        try { localStorage.setItem('mc2-invert-mouse', String(value)); } catch {}
      } else {
        await post('/control', {action: 'save_settings', preferences: {invert_mouse: value}});
      }
      invertMouse = value;
      flightMouse.clear();
    },
  },
  getActiveVisual: () => activeVisualPreset,
  getDisplayState: () => ({ aspect: aspectMode, scale: scaleMode }),
  setAspect: mode => { applyAspectMode(mode); quakeConsole.syncActiveButtons(); },
  setScale: mode => { applyScaleMode(mode); quakeConsole.syncActiveButtons(); },
  setTimescale: value => { void post('/control', {action: 'timescale', scale: value}); },
  boot: async () => {
    if (document.documentElement.hasAttribute('data-standalone')) {
      throw new Error('Save your game, then choose Stop server in OpenCarpet2 to change players.');
    }
    await recorder?.finish();
    const known = sessionStorage.getItem('carpet-launcher');
    if (known) { location.href = known; return; }
    if (staticCampaign) { location.assign('/'); return; }
    if (localRuntime) throw new Error('Choose the installation before opening the campaign');
    const {port} = await responseJson<{port: number}>(await fetch('/launcher/start', {method:'POST'}));
    const launcher = new URL(location.origin);
    launcher.port = String(port);
    location.href = launcher.href;
  },
  fps: () => element('fps').textContent || '',
  onToggle: open => {
    if (open) {
      clearInput(); clearMenuKeys();
      intentionalUnlock = document.pointerLockElement === canvas;
    }
  },
});
const reportButton = document.createElement('button');
reportButton.type = 'button'; reportButton.textContent = 'Report a bug'; reportButton.title = 'Preview a screenshot and a GitHub draft (F9)';
reportButton.addEventListener('click', () => openFeedbackModal(feedbackContext(), feedbackOptions));
(document.querySelector('#quake-console .qc-group-tools') ?? document.querySelector('#quake-console .qc-actions'))?.append(reportButton);
const recorder = flightMix && reportButton.parentElement
  ? installFlightRecorder(canvas, reportButton.parentElement, flightMix, () => playing, () => gameplayAudio.activate(),
      active => { if (display instanceof TributeWorldRenderer) display.setRecording(active); })
  : undefined;
const nativeFrontend = new NativeFrontend(nativeCanvas,
  async (elapsed_us, events, full) => staticCampaign
    ? readFrontend(await gameRequest('/original-api/frontend', {
        method: 'POST', body: JSON.stringify({ elapsed: elapsed_us, events }),
      }))
    : await post('/control', {action: 'frontend_frame', elapsed_us, events, full, map_delta: true}) as NativeFrontendReply,
  nativeFrontendChanged, () => gameplayAudio.activate(), () => gameplayAudio.audioContext(), fail);
const gamepad = new GamepadPoller();
let padObjective = false;
let previousLife: number | undefined;
function hoveredSpell() {
  return spellMenu?.spells.find(row => row.menu_slot === hoveredSlot && row.acquired &&
    row.holder_actor !== undefined && row.menu_help?.definition_enabled);
}
function stepSpellTier(delta: number): void {
  const row = hoveredSpell();
  if (row && spellMenu) {
    spellFocus = 'grid';
    spellMenu.hovered_tier = hoveredTier = Math.max(0, Math.min(row.unlocked_tier, hoveredTier + delta));
  }
}
function assignHoveredSpell(hand: 'left' | 'right'): void {
  const row = hoveredSpell();
  if (row && hoveredTier <= row.unlocked_tier) void control('assign_spell', {spell_id: row.id, tier: hoveredTier, hand});
}

function pollGamepad(): void {
  requestAnimationFrame(pollGamepad);
  gamepad.poll(flightMouse, playing && !nativeFrontend.isActive() && !quakeConsole.isOpen() && !isAbandonVisible());
  // Reconcile both hands before flushing. A simultaneous press on the
  // other trigger belongs to this same poll, including after a disconnect.
  const triggers = (gamepad.held('lt') ? 1 : 0) | (gamepad.held('rt') ? 2 : 0);
  if (padCasts.reconcile(triggers)) queueMicrotask(() => requestInputFlush(true));
  if (gamepad.consolePressed) { quakeConsole.toggle(); return; }
  const now = performance.now();
  if (!canSmartPing() || (smartPing.isHeld('gamepad') && !gamepad.connected())) smartPing.cancel();
  else {
    if (gamepad.pressed('right')) smartPing.press('gamepad', now);
    smartPing.update(now);
    smartPing.aim(...gamepad.rightAim);
    if (gamepad.released('right')) finishSmartPing('gamepad', now);
  }
  if (quakeConsole.isOpen()) {
    if (gamepad.pressed('b')) quakeConsole.toggle(false);
    else gamepadMenu(gamepad, document.getElementById('quake-console')!);
    return;
  }
  if (nativeFrontend.isActive()) { nativeFrontend.gamepad(gamepad); return; }
  if (!playing || isAbandonVisible()) { gamepadMenu(gamepad, document); return; }
  if (gamepad.pressed('start')) { void control('pause'); return; }
  if (nativeMenus.spells_open || gamepad.held('x') || gamepad.released('x')) {
    if (gamepad.pressed('x')) {
      spellControlHeld = true;
      void control('menu', {menu_action: 'open_spell_menu'});
    }
    if (gamepad.released('x')) releaseSpellKey();
    const direction = gamepad.direction(true);
    if (direction === 'left') hoveredSlot = Math.floor(hoveredSlot / 13) * 13 + (hoveredSlot + 12) % 13;
    if (direction === 'right') hoveredSlot = Math.floor(hoveredSlot / 13) * 13 + (hoveredSlot + 1) % 13;
    if (direction === 'up' || direction === 'down') hoveredSlot = (hoveredSlot + 13) % 26;
    const spell = hoveredSpell();
    if (direction && spellMenu) {
      spellFocus = 'grid';
      spellMenu.hovered_slot = hoveredSlot;
      spellMenu.hovered_tier = hoveredTier = spell?.menu_help?.selected_tier ?? 0;
    }
    if (gamepad.pressed('lb')) stepSpellTier(-1);
    if (gamepad.pressed('rb')) stepSpellTier(1);
    if (spell?.holder_actor !== undefined) {
      if (gamepad.pressed('y')) void control('mark_spell', {
        spell_id: spell.id, hand: spell.marked_hand === 'none' ? 'left' : 'none', holder_actor: String(spell.holder_actor),
      });
      for (const [trigger, hand] of [['lt', 'left'], ['rt', 'right']] as const) {
        if (gamepad.pressed(trigger)) assignHoveredSpell(hand);
      }
    }
    if (gamepad.pressed('b')) releaseSpellKey();
    return;
  }
  if (gamepad.pressed('view') || gamepad.pressed('y') || (nativeMenus.map_open && gamepad.pressed('b'))) {
    void control('map'); return;
  }
  if (nativeMenus.map_open) {
    if (gamepad.pressed('lb') || gamepad.released('lb')) {
      informationHeld = gamepad.held('lb');
      syncPlayerInformation();
    }
    return;
  }
  if (gamepad.pressed('a')) queuedRecovery = true;
  if (gamepad.pressed('b') || gamepad.pressed('l3')) queuedFullStops = 1;
  if (gamepad.pressed('up')) padObjective = true;
  for (const [bumper, hand] of [['lb', 'left'], ['rb', 'right']] as const)
    if (gamepad.pressed(bumper)) void control('cycle_marked_spell', {hand, direction: 'next'});
  if (gamepad.pressed('lt')) padCasts.press(0, true);
  if (gamepad.pressed('rt')) padCasts.press(2, true);
  if (gamepad.pressed('lt') || gamepad.pressed('rt')) {
    requestInputFlush(true);
    gamepad.rumble(.18, 0, 40);
  }
}
requestAnimationFrame(pollGamepad);
const campaignMusic = new OriginalCampaignMusic(API, () => gameplayAudio.audioContext(), undefined, flightMix?.output,
  staticCampaign ? demoRoot + '/' : document.querySelector<HTMLMetaElement>('meta[name="campaign-score"]')?.content);
const titleMusicButton = element<HTMLButtonElement>('title-music');
const titleMusic = element<HTMLAudioElement>('title-audio');
function unlockAudio(): void {
  if (typeof AudioContext === 'undefined') return;
  gameplayAudio.activate();
  if (campaignMusic.needsGesture) campaignMusic.activate();
  if (!titleMusicButton.hidden && titleMusic.paused && !document.getElementById('original-intro')) {
    if (!titleMusic.src) titleMusic.src = staticCampaign ? demoRoot + '/title.' + scoreFormat(titleMusic) : API + '/assets/title-music';
    void titleMusic.play().catch(() => {});
  }
}

const objectiveSpeech = new OriginalSpeech(API, () => gameplayAudio.audioContext(), action => {
  gameplayAudio.speechMix(action); if (!modernRequested) campaignMusic.speechMix(action);
}, cue => {
  void post('/control', { action: 'speech_complete', generation: cue.generation,
    event_sequence: cue.sequence }).catch(error => console.error('Objective speech completion:', error));
}, flightMix?.output, staticCampaign ? async (cue, signal) => {
  if (owner?.speech) return new Response(speechWave(owner.speech, cue));
  if (cue.track > 5) throw new Error('This voice track requires the original disc audio');
  return fetch(cue.segment === 0 ? briefingUrl(cue.track) : demoRoot + '/speech' + cue.track + '-' + cue.segment + '.mp3', { signal });
} : undefined);

function setHint(text: string, controls = false): void {
  const hint = element('hint');
  hint.classList.toggle('controls', controls);
  hint.textContent = livingHud ? text.replace(/(?:Left|Right)(Control|Shift|Alt)/g,(_,key:string)=>key==='Control'?'Ctrl':key)
    .replace(/(Ctrl|Shift|Alt) or \1/g,'$1') : text;
}

function updateMapInspectionLabel(text: string | null): void {
  const label = text ? `Map inspection: ${text}` : livingHud && !mapHasExit
    ? `Hold ${informationLabel()} for player information.`
    : `Map inspection: click or tap an exit marker. Hold ${informationLabel()} for player information.`;
  canvas.setAttribute('aria-label', label);
  const exit = mapHasExit ? 'Select an exit to inspect  ·  ' : '';
  setHint(livingHud ? (text ? '' : `${exit}Hold ${informationLabel()} for sorcerers`) : label);
}

const keyChoices = sourceKeyChoices;
function informationLabel(): string { return modernRequested ? 'Alt' : keyChoices('LeftAlt', configuredNames[6] ?? 'LeftAlt', configuredNames[9] ?? 'LeftAlt'); }
function controlsHint(spells = false): string {
  if (spells) {
    const mark = modernRequested ? 'Shift' : keyChoices('LeftShift', configuredNames[7] ?? 'RightShift');
    if (livingHud) return `Drag to a tier  ·  Enter equips left  ·  Shift + Enter equips right  ·  ${mark} + click to mark`;
    return `Drag to a tier and release to equip · ←/→ choose tier · Enter equips left, Shift+Enter right · ${mark}+click marks a hand`;
  }
  if (modernRequested) return 'Shift+click: next marked spell · Alt+click: previous · Hold Alt on map: player information · Ctrl: spells';
  return `${keyChoices('LeftShift', configuredNames[8] ?? 'RightShift')} + click: next · ${keyChoices('LeftAlt', configuredNames[9] ?? 'LeftAlt')} + click: previous · Hold ${informationLabel()} on map: player information · ${configuredNames[5] ?? 'LeftControl'}: spells`;
}
function updateControlsHelp(): void {
  if (modernRequested) return;
  const lines = [...element('controls').childNodes].filter(node => node.nodeType === Node.TEXT_NODE && node.textContent?.trim());
  const start = lines.length === 5 ? 1 : lines.length === 4 ? 0 : -1;
  if (start < 0) return;
  const values = [
    `Hold ${configuredNames[5] ?? 'LeftControl'} for spells · Drag to a tier and release to assign a hand · ${keyChoices('LeftShift', configuredNames[7] ?? 'RightShift')} + click to mark`,
    `In flight, ${keyChoices('LeftShift', configuredNames[8] ?? 'RightShift')} + click: next · ${keyChoices('LeftAlt', configuredNames[9] ?? 'LeftAlt')} + click: previous`,
    `${configuredNames[4] ?? 'Return'} or both mouse buttons: map${configuredMapCode === 'Enter' ? ' · Tab: map' : ''} · Hold ${informationLabel()} on map: player info`,
  ];
  values.forEach((value, index) => { if (lines[index + start]!.textContent !== value) lines[index + start]!.textContent = value; });
}
function applyPreferences(prefKeys?: readonly string[], mapKey?: string | null, nextInvert?: unknown, nextSensitivity?: unknown): void {
  if (Array.isArray(prefKeys)) {
    configuredNames = prefKeys;
    configuredKeys = prefKeys.map(preferenceKeyCode);
    configuredMapCode = mapKey !== undefined ? preferenceKeyCode(mapKey) : (configuredKeys[4] ?? null);
    if (!modernRequested && prefKeys.length >= 4) {
      element('flight-keys').textContent = `${prefKeys.slice(0, 4).join(' / ')} move · Mouse steers`;
    }
    updateControlsHelp();
  } else if (mapKey !== undefined) {
    configuredMapCode = preferenceKeyCode(mapKey);
    updateControlsHelp();
  }
  if (!deviceMouse && typeof nextInvert === 'boolean' && invertMouse !== nextInvert) {
    invertMouse = nextInvert;
    if (quakeConsole.isOpen()) quakeConsole.syncActiveButtons();
  }
  if (typeof nextSensitivity === 'number' && Number.isFinite(nextSensitivity)) {
    mouseSensitivity = Math.max(10, Math.min(400, nextSensitivity));
  }
}
function menuKeys() {
  if (!modernRequested) return sourceMenuKeys(heldMenuKeys, configuredKeys);
  const shift = heldMenuKeys.has('ShiftLeft') || heldMenuKeys.has('ShiftRight');
  const alt = heldMenuKeys.has('AltLeft') || heldMenuKeys.has('AltRight');
  return { spells: heldMenuKeys.has('ControlLeft') || heldMenuKeys.has('ControlRight'),
    information: alt, mark: shift, next: shift, previous: alt };
}
// The cursor owns motion from the opening input through the last visible
// spell frame. Only the simulation can admit a selection or assignment.
function spellPointerActive(): boolean {
  return spellControlHeld || touchSpellMenuOpen || nativeMenus.spells_open;
}

function clearMenuKeys(): void {
  spellFocus = null;
  spellGuide.hide();
  heldMenuKeys.clear(); spellControlHeld = false; informationHeld = false; spellCloseOnRelease = false;
  touchSpellMenuOpen = false;
  spellPointerPress = null; hud?.cancelSpellAssignment(); mapMouseChord.clear();
}

function closeSpellMenu(): void {
  if (!playing) return;
  lastSpellClose = performance.now();
  void control('menu', { menu_action: 'close_spell_menu' });
}

function releaseSpellKey(): void {
  spellControlHeld = false;
  if (touchSpellMenuOpen) return;
  spellCloseOnRelease = spellPointerPress !== null;
  if (!spellCloseOnRelease) closeSpellMenu();
}

function syncSpellMenu(): void {
  // A lost keyup or pause can outlive the browser's physical key state.
  // Reconcile against a new native observation after queued input has drained.
  if (!busy && !isAbandonVisible() && nativeMenus.spells_open && !spellControlHeld &&
      !touchSpellMenuOpen && !spellPointerPress && performance.now() - lastSpellClose >= 120) {
    closeSpellMenu();
  }
}

function levelName(levelId: string | null | undefined): string {
  return missionName(levelId) ?? 'Level 1';
}

class IndexedDisplay {
  private readonly renderer = new THREE.WebGLRenderer({ canvas, antialias: false, alpha: false,
    powerPreference: 'high-performance' });
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  private readonly indices = new THREE.DataTexture(new Uint8Array(DISPLAY_WIDTH * DISPLAY_HEIGHT), DISPLAY_WIDTH, DISPLAY_HEIGHT,
    THREE.RedFormat, THREE.UnsignedByteType);
  private readonly palette = new THREE.DataTexture(new Uint8Array(1024), 256, 1, THREE.RGBAFormat, THREE.UnsignedByteType);
  private readonly paletteBytes = new Uint8Array(1024);
  private hasPresented = false;
  readonly gpu: string;

  constructor() {
    this.renderer.setPixelRatio(1); this.renderer.setSize(DISPLAY_WIDTH, DISPLAY_HEIGHT, false);
    this.renderer.toneMapping = THREE.NoToneMapping;
    for (const texture of [this.indices, this.palette]) {
      texture.minFilter = THREE.NearestFilter; texture.magFilter = THREE.NearestFilter;
      texture.colorSpace = THREE.NoColorSpace; texture.generateMipmaps = false;
    }
    const material = new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, depthTest: false, depthWrite: false,
      blending: THREE.NoBlending, toneMapped: false,
      uniforms: { sourceIndices: { value: this.indices }, sourcePalette: { value: this.palette } },
      vertexShader: `precision highp float;
        in vec3 position; in vec2 uv; out vec2 sourceUv;
        void main(){ sourceUv=uv; gl_Position=vec4(position.xy,0.,1.); }`,
      fragmentShader: `precision highp float;
        uniform sampler2D sourceIndices; uniform sampler2D sourcePalette;
        in vec2 sourceUv; out vec4 pixel;
        void main(){
          ivec2 p=clamp(ivec2(sourceUv.x*640.,(1.-sourceUv.y)*480.),ivec2(0),ivec2(639,479));
          int index=int(floor(texelFetch(sourceIndices,p,0).r*255.+.5));
          pixel=vec4(texelFetch(sourcePalette,ivec2(index,0),0).rgb,1.);
        }`,
    });
    this.scene.add(new THREE.Mesh(new THREE.PlaneGeometry(2, 2), material));
    const gl = this.renderer.getContext(); const info = gl.getExtension('WEBGL_debug_renderer_info');
    this.gpu = info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : String(gl.getParameter(gl.RENDERER));
    this.renderer.render(this.scene, this.camera);
  }

  present(indices: Uint8Array, palette: Uint8Array): void {
    if (indices.length !== DISPLAY_WIDTH * DISPLAY_HEIGHT) throw new Error('Incomplete Original display composition');
    (this.indices.image.data as Uint8Array).set(indices);
    for (let i = 0; i < 256; i++) {
      this.paletteBytes[i * 4] = palette[i * 3]!; this.paletteBytes[i * 4 + 1] = palette[i * 3 + 1]!;
      this.paletteBytes[i * 4 + 2] = palette[i * 3 + 2]!; this.paletteBytes[i * 4 + 3] = 255;
    }
    (this.palette.image.data as Uint8Array).set(this.paletteBytes);
    this.indices.needsUpdate = true; this.palette.needsUpdate = true;
    this.hasPresented = true;
    this.renderer.render(this.scene, this.camera);
  }

  renderNow(): boolean {
    if (!this.hasPresented) return false;
    this.renderer.render(this.scene, this.camera);
    return true;
  }
}

type GeometryDisplay = OriginalWorldRenderer | ModernWorldRenderer | TributeWorldRenderer;
function isGeometryDisplay(value: IndexedDisplay | GeometryDisplay): value is GeometryDisplay {
  return value instanceof OriginalWorldRenderer || value instanceof ModernWorldRenderer || value instanceof TributeWorldRenderer;
}
interface CoopInfo {
  code: string;
  mode?: 'coop' | 'pvp';
  player_count: number;
  human_count?: number;
  wingmen?: number;
  sim_slots?: number[];
  slot?: number;
  sim_slot?: number;
  winner_slot?: number | null;
  friendly_fire?: string;
  level_id?: string;
}
let activeCoop: CoopInfo | null = null;
function formatCoopPill(coop: CoopInfo): string {
  const humans = coop.human_count ?? coop.player_count;
  const wingmen = coop.wingmen ?? Math.max(0, coop.player_count - humans);
  const pvp = coop.mode === 'pvp';
  const parts = [pvp ? 'PvP' : 'Co-op'];
  if (humans > 1) parts.push(`${humans} pilots`);
  if (wingmen > 0) {
    const role = pvp ? (wingmen === 1 ? 'rival' : 'rivals') : (wingmen === 1 ? 'wingman' : 'wingmen');
    parts.push(`${wingmen} AI ${role}`);
    if (!pvp) parts.push('Press F to command');
  }
  if (coop.code && coop.code !== 'SOLO') parts.push(`Room ${coop.code}`);
  return parts.join(' · ');
}
function updateCoopPill(coop: CoopInfo | null | undefined, visible: boolean): void {
  if (coop !== undefined) activeCoop = coop;
  if (!visible || !activeCoop) {
    coopPill.hidden = true;
    return;
  }
  const humans = activeCoop.human_count ?? activeCoop.player_count;
  const wingmen = activeCoop.wingmen ?? Math.max(0, activeCoop.player_count - humans);
  if (humans <= 1 && wingmen <= 0) {
    coopPill.hidden = true;
    return;
  }
  coopPill.textContent = formatCoopPill(activeCoop);
  coopPill.hidden = false;
}

interface BridgeStatus {
  tmap_receipt_sequence?: boolean;
  visual_pack?: boolean;
  world_token?: string;
  legacy_repaint?: boolean;
  ai?: { mod: { name: string; version: string; policies: { path: string; role: string }[] } | null;
    tier: string; wingmen: number; ping: SmartPing | null };
  coop?: CoopInfo | null;
  native_frontend?: boolean;
  preference_keys?: string[];
  ready: boolean;
  level_id?: string | null;
  renderer?: 'indexed' | 'geometry';
  error?: string | null;
  running?: boolean;
  paused?: boolean;
  next_sequence?: number;
  has_save?: boolean;
  phase?: string;
  asset_revision?: number;
  can_refresh_assets?: boolean;
  speech_enabled?: boolean | null;
  speech_available?: boolean;
  can_play_intro?: boolean;
  media?: { clip_id: string } | null;
  mission_number?: number;
  return_clip?: number;
  settings?: MediaAudioSettings & Record<string, string | number | boolean | string[]>;
  save_slots?: { slot: number; occupied: boolean; name: string; level_id: string | null; phase: string | null; saved_at: number | null }[];
  campaign_menu?: CampaignAtlasState & {
    completion_statistics?: {
      spells_found_percent: number; hit_accuracy_percent: number; creatures_killed_percent: number;
      mana_collected_percent: number; time_taken_seconds: number;
    };
  } | null;
}
interface BridgeState extends OriginalHudState {
  ping_context?: PingContext;
  voxel?: { world_generation: string; revision: string; content_hash: string; removed_count: number } | null;
  sequence: number | string;
  asset_revision?: number;
  runtime_generation: number | string;
  session_generation: number | string;
  tick: number | string;
  paused: boolean;
  flight_assistance_sequence?: number;
  resolution_mode?: number;
  show_help?: boolean;
  reflections?: boolean;
  flat_shading?: boolean;
  sky?: boolean;
  shadows?: boolean;
  viewport_size?: number;
  minimap_visible?: boolean;
  source_player_names_visible?: boolean;
  spell_visuals?: number[]; spell_viewer?: number;
  recent_meteor_hits?: number[];
  wizard_entities?: { source_slot: number; entity: number; is_ai: boolean; life: number | null; max_life: number | null }[];
  sound_enabled?: boolean;
  sound_volume?: number;
  music_enabled?: boolean;
  music_volume?: number;
  campaign_music?: CampaignMusicState | null;
  map_key?: string | null;
  preference_keys?: string[];
  invert_mouse?: boolean;
  mouse_sensitivity?: number;
  gameplay_audio?: GameplayVoice[];
  objective_speech?: ObjectiveSpeechCue[];
  speech_enabled?: boolean;
  speech_available?: boolean;
  campaign_effects?: {generation: string; sequence: string; kind: number; code: number; value0: number; value1: number}[];
  hint_entities?: { entity: number; x: number; y: number }[];
  tmap_pixels?: { selector: number; pixels: string }[];
  source_menu_admission?: { map_open: boolean; spells_open: boolean; player_information_open: boolean } | null;
  source_menu_state?: number;
  objective?: { is_level_end: number; text_selector: number } | null;
  coop?: CoopInfo | null;
  player_pose: { x: number; y: number; z: number; yaw: number };
}

async function responseJson<T>(response: Response): Promise<T> {
  const value = await response.json();
  if (!response.ok) throw new Error(typeof value.error === 'string' ? value.error : value.error?.message ?? `Game request failed (${response.status})`);
  return value as T;
}

let feedbackStatusRequest = 0;
let cachedFeedbackStatusRequest = 0;
async function readStatus(timeout = localRuntime ? 180000 : 10000): Promise<BridgeStatus> {
  const request = ++feedbackStatusRequest;
  const status = await responseJson<BridgeStatus>(await gameRequest(API + '/status' + slotSuffix('?'), { cache: 'no-store',
    signal: staticCampaign && request === 1 ? undefined : AbortSignal.timeout(timeout) }));
  if (request > cachedFeedbackStatusRequest) {
    cachedFeedbackStatusRequest = request;
    latestFeedbackStatus = status;
    rememberFeedbackMission(status.level_id, status.phase);
  }
  return status;
}

function showCampaign(status: BridgeStatus, launchedFromHub = false): boolean {
  const phase = status.can_refresh_assets ? 'refresh_assets' : status.phase;
  if (!phase || phase === 'playing' || phase === 'paused') return false;
  if (presentedRevision !== null && !completedFlight &&
      (phase === 'results' || (phase === 'room_results' && status.campaign_menu?.phase === 'results'))) {
    completedFlight = true;
    flightEvent(`clear.${flightMission}`, 'complete');
  }
  void recorder?.finish();
  updateCoopPill(null, false);
  pingScene = null;
  lastLocalPing = null;
  // Results, cutscenes and the campaign map all need an absolute pointer.
  // End flight before unlocking so pointerlockchange cannot pause the next scene.
  playing = false;
  polling = false;
  if (document.pointerLockElement === canvas) document.exitPointerLock();
  if (nativeMode && phase !== 'media') {
    campaignPhase = phase;
    clearMenuKeys(); clearInput(); gameplayAudio.stop(); campaignMusic.stop(); objectiveSpeech.stop();
    if (display && isGeometryDisplay(display)) display.setPlaying(false);
    if (staticCampaign && status.return_clip) {
      const clip = status.return_clip === 1 ? playOpening('cut1') : Promise.resolve();
      void clip.then(() => post('/control', {action: 'finish_return'}))
        .then(() => nativeFrontend.show()).catch(fail);
    } else nativeFrontend.show();
    return true;
  }
  if (nativeMode) nativeFrontend.hide();
  campaignPhase = phase;
  if (!localRuntime && status.renderer === 'geometry') document.body.dataset.renderer = 'geometry';
  atlasState = null;
  campaignAtlas.hidden = true;
  curtain.dataset.screen = phase;
  spellCursor.hidden = true;
  element('fps').hidden = true;
  const menuMusic = phase === 'title' && !localRuntime && status.settings?.music_enabled === true;
  if (!menuMusic) titleMusic.pause();
  else {
    if (!titleMusic.src) titleMusic.src = API + '/assets/title-music';
    titleMusic.volume = (status.settings?.music_volume ?? 127) / 127;
    void titleMusic.play().catch(() => {});
  }
  titleMusicButton.hidden = !menuMusic;
  campaignMusic.stop();
  gameplayAudio.stop();
  objectiveSpeech.stop();
  hasSave = status.has_save === true;
  hasSaveSlots = Boolean(status.save_slots?.length);
  abandonOpen = false; localAbandonOpen = false; element('abandon-dialog').hidden = true;
  clearMenuKeys(); clearInput();
  if (isGeometryDisplay(display)) display.setPlaying(false);
  for (const id of ['controls', 'play', 'pause', 'save', 'load', 'slots', 'reset', 'speech', 'settings', 'abandon', 'menu', 'touch',
    'look-hint', 'hint', 'retry', 'campaign-intro', 'campaign-title', 'campaign-unlock-all']) element(id).hidden = true;
  if (phase === 'media') {
    curtain.hidden = true;
    if (!campaignMedia) {
      const player = new OriginalMediaPlayer(element('stage'), API, async (elapsed, input, escape) =>
        await post('/control', { action: 'media_frame', elapsed_us: elapsed, input, escape }) as MediaReply,
        status.settings, typeof AudioContext === 'undefined' ? null : gameplayAudio.prepare());
      campaignMedia = player;
      // Carry Play into the silent welcome screen only. The media owner still
      // handles the transition, intro, and any subsequent skip gestures.
      void player.run(launchedFromHub && status.media?.clip_id === 'welcome').then(async () => {
        if (campaignMedia !== player) return;
        campaignMedia = null;
        const next = await readStatus();
        if (nativeMode && next.phase === 'playing') await nativeFrontendChanged(next);
        else showCampaign(next);
      }).catch(error => {
        if (campaignMedia !== player) return;
        campaignMedia = null;
        if (nativeMode) { fail(error); return; }
        curtain.hidden = false; element('campaign').hidden = false;
        element('campaign-continue').hidden = true; element('campaign-picker').hidden = true;
        const retry = element<HTMLButtonElement>('campaign-enter');
        retry.hidden = false; retry.disabled = false; retry.textContent = 'Retry media';
        message.textContent = error instanceof Error ? error.message : String(error);
      });
    }
    return true;
  }
  curtain.hidden = false;
  element('campaign').hidden = false;
  message.textContent = status.error ?? '';
  const menu = status.campaign_menu;
  const roomResults = phase === 'room_results' && hasCoopSlot;
  const results = menu?.phase === 'results' && (status.phase === 'results' || roomResults);
  const select = menu?.phase === 'mission_select' && status.phase === 'mission_select';
  if (localRuntime && !staticCampaign && results) message.textContent = 'NightSpire complete. This playtest includes one mission.';
  const heading = curtain.querySelector('h2')!;
  heading.textContent = results ? `${levelName(menu.completed_level_id)} · Results` :
    select ? 'Campaign map' : phase === 'refresh_assets' ? 'Mission assets unavailable' :
    phase === 'loading' ? 'Loading mission' : phase === 'title' ? 'Main menu' : phase;
  document.title = `Magic Carpet II · ${heading.textContent}`;
  const stats = element('campaign-stats');
  stats.hidden = !results;
  stats.replaceChildren();
  if (results && menu.completion_statistics) {
    const row = menu.completion_statistics;
    const seconds = row.time_taken_seconds;
    for (const [name, value] of [
      ['Spells found', `${row.spells_found_percent}%`], ['Hit accuracy', `${row.hit_accuracy_percent}%`],
      ['Creatures killed', `${row.creatures_killed_percent}%`], ['Mana collected', `${row.mana_collected_percent}%`],
      ['Time taken', `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`]
    ] as const) {
      const term = document.createElement('dt'), detail = document.createElement('dd');
      term.textContent = name; detail.textContent = value; stats.append(term, detail);
    }
  }
  const menuStyleBtn = element<HTMLButtonElement>('menu-style');
  menuStyleBtn.hidden = phase !== 'title' || localRuntime || modernRequested;
  if (!document.body.dataset.menuStyle) {
    document.body.dataset.menuStyle = tributeRequested ? 'launcher' : 'og';
  }
  menuStyleBtn.textContent = document.body.dataset.menuStyle === 'og' ? 'Launcher Menu' : 'OG Menu';
  if (phase === 'title' && document.body.dataset.menuStyle === 'og' && !localRuntime && !modernRequested) {
    startupMenu.start();
  } else {
    startupMenu.stop();
  }
  const continueButton = element<HTMLButtonElement>('campaign-continue');
  if (roomResults) {
    document.body.dataset.gameMenu = 'results';
    heading.textContent = levelName(status.level_id ?? '') + ' · Results';
    const match = status.coop;
    if (match?.mode === 'pvp') {
      const seat = match.sim_slots?.findIndex(slot => slot === match.winner_slot) ?? -1;
      message.textContent = seat < 0 ? 'Draw' : seat === coopSlot ? 'Victory' : `Wizard ${seat + 1} wins`;
    } else {
      message.textContent = results ? 'Mission complete' : 'Mission ended';
    }
    document.title = `Magic Carpet II · ${heading.textContent}`;
    for (const id of ['campaign-title', 'campaign-enter', 'campaign-picker']) element(id).hidden = true;
    continueButton.textContent = 'Return to hub';
    continueButton.hidden = false;
    continueButton.focus();
    return true;
  }
  continueButton.hidden = localRuntime || (!results && phase !== 'title');
  continueButton.textContent = results ? 'Continue' : 'Open campaign';
  element('campaign-intro').hidden = phase !== 'title' || !status.can_play_intro;
  element('campaign-title').hidden = !select;
  element('campaign-unlock-all').hidden = localRuntime || !select || (menu?.available_levels.length ?? 0) >= 30;
  element('settings').hidden = !status.settings || (phase !== 'title' && !select);
  element('campaign-picker').hidden = !select;
  const enter = element<HTMLButtonElement>('campaign-enter');
  enter.hidden = !select && phase !== 'loading' && phase !== 'refresh_assets';
  enter.textContent = select ? 'Enter mission' : 'Retry loading mission';
  enter.disabled = false;
  if (select) {
    missionPicker.replaceChildren(...menu.available_levels.map(id => new Option(levelName(id), id, false, id === menu.selected_level_id)));
    enter.disabled = !missionPicker.value;
  }
  if (!localRuntime && !modernRequested && (select || results || phase === 'title')) {
    const activeAtlas = select || results ? menu : null;
    atlasState = activeAtlas;
    void loadCampaignArt().then(() => {
      if (activeAtlas && activeAtlas === atlasState) {
        campaignArt.render(activeAtlas);
        if (select) campaignArt.select(missionPicker.value);
        curtain.dataset.screen = 'atlas';
      }
    }).catch(error => console.warn(error));
  }
  if (!modernRequested && (select || phase === 'title')) {
    element('save').hidden = !select;
    const load = element<HTMLButtonElement>('load');
    load.hidden = false;
    load.disabled = !status.has_save;
    element('slots').hidden = localRuntime || !(status.save_slots?.length);
  }
  return true;
}

async function selectCampaignMission(): Promise<void> {
  const chosen = element<HTMLSelectElement>('campaign-level').value;
  const status = await readStatus();
  if (chosen !== status.campaign_menu?.selected_level_id)
    await post('/control', { action: 'select_mission', level_id: chosen });
}

async function advanceCampaign(menuAction?: 'play_intro' | 'return_title' | 'unlock_all_missions'): Promise<void> {
  if (campaignPhase === 'room_results') {
    leavingPage = true;
    location.assign('/');
    return;
  }
  if (busy) return;
  controlsPending++; busy = true; controlVersion++;
  try {
    if (menuAction) {
      await post('/control', { action: menuAction });
      showCampaign(await readStatus());
    } else if (campaignPhase === 'media') {
      showCampaign(await readStatus());
    } else if (campaignPhase === 'results') {
      await post('/control', { action: 'dismiss_results' });
      showCampaign(await readStatus());
    } else if (campaignPhase === 'title') {
      await post('/control', { action: 'open_campaign' });
      showCampaign(await readStatus());
    } else if (campaignPhase === 'mission_select' || campaignPhase === 'loading' || campaignPhase === 'refresh_assets') {
      if (campaignPhase === 'mission_select') await selectCampaignMission();
      message.textContent = 'Loading mission…';
      const enter = element<HTMLButtonElement>('campaign-enter');
      enter.disabled = true;
      await post('/control', { action: campaignPhase === 'refresh_assets' ? 'refresh_assets' : 'start_mission' })
        .finally(() => { enter.disabled = false; });
      const status = await readStatus();
      if (!showCampaign(status)) {
        // Replace the renderer and all package-bound assets together.
        sessionStorage.setItem(enterMissionKey, JSON.stringify([status.level_id, status.asset_revision]));
        location.reload();
      }
    }
  } catch (error) {
    try { showCampaign(await readStatus()); } catch { /* Keep the current controls available for a retry. */ }
    message.textContent = error instanceof Error ? error.message : String(error);
  } finally { controlsPending--; busy = controlsPending > 0; }
}

let stream: OriginalStream<BridgeState> | undefined;
let nextStreamAttempt = 0;
let streamOpening = false;

function recoveringSeat(): boolean {
  return hasCoopSlot && playing && !!stream && !stream.active && !stream.phaseChanged &&
    nextStreamAttempt === 0;
}

async function openFlightStream(handshakeMs?: number): Promise<void> {
  if (streamOpening || stream?.active || leavingPage) return;
  streamOpening = true;
  try {
    const url = new URL(API + '/stream' + slotSuffix('?'), location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const opened = await OriginalStream.open<BridgeState>(url, handshakeMs).catch(() => undefined);
    if (!opened) return;
    if (leavingPage || !connected) { opened.close(); return; }
    if (roomFlight) flightEvent('', stream ? 'resumed' : 'stream');
    stream = opened;
    lastSentInput = '';
    opened.ondisconnect = () => {
      if (stream !== opened) return;
      if (opened.phaseChanged) return;
      if (roomFlight && !leavingPage) flightEvent('', 'lost');
      if (landscapeInput()) clearInput();
      else lastSentInput = '';
      if (playing && !leavingPage) requestInputFlush(true);
    };
  } finally {
    nextStreamAttempt = performance.now() + 5000;
    streamOpening = false;
  }
}

let requestTail: Promise<unknown> = Promise.resolve();
function post(path: string, fields: Record<string, unknown>): Promise<Record<string, unknown>> {
  const request = async (): Promise<Record<string, unknown>> => {
    const body = JSON.stringify({ sequence: inputSequence, ...fields });
    let networkError: unknown;
    // A retry retains the same sequence and exact body. The backend owns
    // admission/deduplication; it must never execute a repeated cast twice.
    for (let attempt = 0; attempt < 2; attempt++) {
      let response: Response;
      const frontendInput = fields.action === 'frontend_frame' && Array.isArray(fields.events) && fields.events.length > 0;
      const timeout = frontendInput || ['debug_warp', 'visual_preset', 'start_mission', 'refresh_assets', 'load', 'load_slot'].includes(String(fields.action)) ? 180000 : 8000;
      try {
        response = (path === '/control' && stream?.active ? await stream.control(JSON.parse(body), timeout) : undefined)
          ?? await gameRequest(API + path + slotSuffix('?'), { method: 'POST', headers: { 'Content-Type': 'application/json' },
            body, signal: staticCampaign && fields.action === 'start_mission' ? undefined : AbortSignal.timeout(timeout) });
      }
      catch (error) { networkError = error; continue; }
      const value = await responseJson<Record<string, unknown>>(response);
      rememberFeedbackMission(value.level_id, value.phase);
      inputSequence++; return value;
    }
    throw networkError ?? new Error('The local game connection was lost');
  };
  const next = requestTail.then(request); requestTail = next.catch(() => undefined); return next;
}

let briefingVoice: HTMLAudioElement | undefined;
function briefingUrl(track: number): string { return demoRoot + '/briefing' + track + '.mp3?v=2'; }
let briefingTrack: number | undefined;
async function nativeFrontendChanged(reply: NativeFrontendReply): Promise<void> {
  if (!nativeMode || leavingPage) return;
  if (reply.joystick) gamepad.configure(reply.joystick);
  if (staticCampaign) {
    if (demoFlight && reply.phase !== lastDiagnosticPhase) {
      lastDiagnosticPhase = reply.phase;
      if (reply.phase === 'title') flightEvent('menu', '');
      if (reply.phase === 'mission_select') flightEvent('map', '');
    }
    const music = (reply.phase === 'title' || reply.phase === 'mission_select' || reply.phase === 'results')
      && reply.music !== false && reply.command !== 6;
    if (music && titleMusicButton.hidden) {
      titleMusicButton.hidden = false;
      if (!titleMusic.src) titleMusic.src = demoRoot + '/title.' + scoreFormat(titleMusic);
      void titleMusic.play().catch(() => {});
    }
    const cue = reply.command === 6 ? undefined : reply.briefing;
    if (cue?.track !== briefingTrack) {
      briefingVoice?.pause();
      if (briefingVoice?.src.startsWith('blob:')) URL.revokeObjectURL(briefingVoice.src);
      briefingTrack = cue?.track;
      briefingVoice = undefined;
      if (cue) {
        const url = owner?.speech ? URL.createObjectURL(speechWave(owner.speech, cue))
          : briefingUrl(cue.track);
        briefingVoice = new Audio(url);
        void briefingVoice.play().catch(error => {
          if (error.name !== 'AbortError') console.error('Campaign briefing:', error);
        });
      }
    }
    if (briefingVoice) briefingVoice.volume = (reply.soundVolume ?? 127) / 127;
    const speaking = briefingVoice && !briefingVoice.paused && briefingVoice.currentTime > 0 &&
      briefingVoice.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA;
    if (music) titleMusic.volume = (reply.volume ?? 127) / 127 * (speaking ? 0.38 : 1);
    else { titleMusicButton.hidden = true; titleMusic.pause(); }
    if (reply.command === 1 || reply.command === 7) {
      nativeFrontend.hide();
      if (reply.command === 7 && owner) {
        // Keep the local folder and campaign in this tab while the player reads the guide.
        await ownerMultiplayer();
        nativeFrontend.show();
        return;
      }
      location.assign(reply.command === 7 ? '/#multiplayer' : '/');
      return;
    }
    if (reply.command === 4) {
      titleMusic.pause(); titleMusicButton.hidden = true;
      nativeFrontend.hide();
      await playOpening('intro');
      nativeFrontend.show();
      return;
    }
    if ((reply.command ?? 0) >= 8) { meter?.wait('mission'); return; }
    const restored = reply.phase === 'paused' && reply.asset_revision !== loadedAssetRevision;
    if (reply.command === 6 || restored) {
      if (demoFlight) flightEvent('load', '');
      // Pausing alone can leave the entire title track downloading.
      titleMusic.removeAttribute('src');
      titleMusic.load();
      // Rust has selected the portal and completed the travel animation.
      // Keep the last frame visible until the delayed progress display.
      meter?.wait('mission');
      if (!restored) await post('/control', { action: 'start_mission' });
      const status = await readStatus();
      if (status.phase !== (restored ? 'paused' : 'playing')) throw new Error(status.error || 'Could not open this mission.');
      campaignPhase = null;
      nativeFrontend.hide();
      // The menu ignores late callbacks once hidden. Flight owns errors
      // from here, including WebGL initialization on the first island.
      try {
        controlVersion++;
        clearMenuKeys(); clearInput();
        gameplayAudio.stop(); objectiveSpeech.stop(); campaignMusic.stop();
        if (display instanceof TributeWorldRenderer || display instanceof OriginalWorldRenderer) display.dispose();
        history.reset(); terrainIdentity = ''; lastFrame = null; lastHudState = null;
        inspectionGeneration = ''; inspectedExit = null;
        nativeMenus = { map_open: false, spells_open: false, player_information_open: false };
        playing = started = false;
        await enterGameplay(status);
      } catch (error) { fail(error); }
      return;
    }
    if (reply.phase === 'title' || reply.phase === 'mission_select' || reply.phase === 'results') {
      if (!campaignPhase && started) showCampaign(await readStatus());
      campaignPhase = reply.phase;
      return;
    }
  }
  if (reply.phase === 'media') { showCampaign(await readStatus()); return; }
  if (reply.phase !== 'playing' && reply.phase !== 'paused') return;
  if (!display) {
    let status = await readStatus();
    if (status.can_refresh_assets) {
      await post('/control', {action: 'refresh_assets'});
      status = await readStatus();
    }
    campaignPhase = null;
    await enterGameplay(status);
    return;
  }
  if ((reply.level_id != null && reply.level_id !== loadedLevelId) ||
      (reply.asset_revision != null && reply.asset_revision !== loadedAssetRevision)) {
    const status = await readStatus();
    if (status.level_id && status.level_id === loadedLevelId && !modernRequested) {
      // Slot loads replace the native session even while paused. Invalidate
      // old reads before loading the new HUD and its first coherent frame.
      controlVersion++; clearMenuKeys(); clearInput();
      gameplayAudio.stop(); objectiveSpeech.stop(); campaignMusic.stop();
      const nextHud = await OriginalHud.load(API);
      const verified = await readStatus();
      if (verified.asset_revision !== status.asset_revision || verified.level_id !== status.level_id)
        throw new Error('Game binding changed while loading the saved mission');
      hud = nextHud; tables = nextHud.tables; loadedAssetRevision = verified.asset_revision;
      history.reset(); terrainIdentity = ''; lastFrame = null; lastHudState = null;
      inspectionGeneration = ''; inspectedExit = null;
      nativeMenus = { map_open: false, spells_open: false, player_information_open: false };
      started = true; playing = verified.running === true && !verified.paused;
      await pollFrame(true);
      if (verified.paused || reply.abandon_open) return;
    } else {
      sessionStorage.setItem(enterMissionKey, JSON.stringify([status.level_id, status.asset_revision]));
      await recorder?.finish();
      leavingPage = true; location.reload(); return;
    }
  }
  if (reply.phase !== 'playing' || reply.paused || reply.abandon_open) return;
  campaignPhase = null; abandonOpen = false; nativeFrontend.hide();
  if (reply.running === false) { await control('start'); return; }
  started = true; playing = true; hideMenu();
  if (isGeometryDisplay(display)) display.setPlaying(true);
  if (!polling) { polling = true; void pollFrame(); }
}

function clearInput(preserveFullStop = false): void {
  smartPing.cancel();
  keys.clear(); padCasts.clear(); consumedCycleButtons.clear();
  mouseCasts.clear();
  if (connected && playing) {
    if (localGame) localGame.sendControl({action: 'reset_input'});
    else if (stream?.active) stream.resetInput();
    // The host releases input when the old stream closes. A delayed HTTP
    // reset could otherwise clear a new cast on the replacement stream.
    else if (!leavingPage && !recoveringSeat()) void post('/control', { action: 'reset_input' }).catch(fail);
  }
  flightMouse.clear(); queuedCasts = 0; queuedRecovery = false;
  removeCastleStage = false; surrenderPlayer = false;
  inputFlushQueued = false;
  if (inputFlushTimer !== null) { window.clearTimeout(inputFlushTimer); inputFlushTimer = null; }
  lastSentInput = '';
  if (!preserveFullStop) queuedFullStops = 0;
}
function showSpeechPreference(enabled: unknown, available: unknown): void {
  speechButton.disabled = available !== true || typeof enabled !== 'boolean';
  speechButton.textContent = speechButton.disabled ? 'Speech unavailable' : `Speech: ${enabled ? 'On' : 'Off'}`;
  if (!curtain.hidden && curtain.dataset.screen === 'pause') {
    speechButton.hidden = !connected || localRuntime || speechButton.disabled;
  }
}
function showMenu(text: string): void {
  element('flight-tip').hidden = true;
  updateCoopPill(undefined, false);
  spellCursor.hidden = true;
  document.body.dataset.gameMenu = 'flight';
  if (nativeMode) { nativeFrontend.show(); return; }
  element('fps').hidden = true;
  curtain.dataset.screen = started ? 'pause' : 'flight-ready';
  if (started && !localRuntime && !modernRequested) void loadCampaignArt().catch(error => console.warn(error));
  message.textContent = text; curtain.hidden = false;
  playButton.hidden = started; pauseButton.hidden = !started;
  const coopSession = isCoop || activeCoop !== null;
  const multiHumanCoop = activeCoop !== null && (activeCoop.human_count ?? activeCoop.player_count) > 1;
  element('save').hidden = !started || localRuntime || coopSession;
  const loadBtn = element<HTMLButtonElement>('load');
  loadBtn.hidden = !started || localRuntime || coopSession;
  loadBtn.disabled = !hasSave;
  element('slots').hidden = !started || localRuntime || coopSession || !hasSaveSlots;
  element('reset').hidden = !started || multiHumanCoop;
  const abandonBtn = element<HTMLButtonElement>('abandon');
  abandonBtn.hidden = !started || (localRuntime && !launchedFromHub);
  abandonBtn.textContent = launchedFromHub ? 'Abandon & Return to Hub…' : 'Abandon mission…';
  speechButton.hidden = !connected || localRuntime || speechButton.disabled;
  element('settings').hidden = !connected || localRuntime || !started;
  menuButton.hidden = true;
  element('touch').hidden = true;
  element('look-hint').hidden = true;
}
let showedFlightTip = false;
function hideMenu(): void {
  if (!showedFlightTip) {
    const tip = element('flight-tip');
    tip.textContent = livingHud
      ? `${configuredNames[0] ?? 'W'} / ${configuredNames[1] ?? 'S'}   Speed  ·  Mouse   Steer  ·  F2   Flight assist  ·  ${configuredNames[5] ?? 'Ctrl'}   Spells`
      : 'Up/W accelerates cruise throttle · Down/S brakes · F2 toggles Flight Assist';
    if (livingHud) tip.textContent = tip.textContent.replace(/LeftControl|RightControl/g,'Ctrl')
      .replace(/UpArrow/g,'↑').replace(/DownArrow/g,'↓');
    tip.hidden = false;
    window.setTimeout(() => { tip.hidden = true; }, 6500);
    showedFlightTip = true;
  }
  updateCoopPill(undefined, true);
  spellCursor.hidden = false;
  spellCursor.style.left = `${spellCursorX * 100}%`;
  spellCursor.style.top = `${spellCursorY * 100}%`;
  if (nativeMode) { nativeFrontend.hide(); curtain.hidden = true; return; }
  localAbandonOpen = false;
  element('abandon-dialog').hidden = !abandonOpen;
  curtain.hidden = true; menuButton.hidden = false; menuButton.textContent = 'Pause';
  element('hint').hidden = false; element('touch').hidden = false;
  setHint(controlsHint(), true);
  element('look-hint').hidden = false;
}
function fail(error: unknown): void {
  // Navigation cancels pending HTTP reads. It is not a failure of the next page.
  if (leavingPage || lastFeedbackError !== null) return;
  // Keep the failure local. Only the hosted page has a sanitizing listener.
  if (demoFlight || roomFlight)
    window.dispatchEvent(new CustomEvent('carpet-fatal', { detail: error }));
  const failure = error instanceof Error && error.name === 'Error' ? error.message : String(error);
  lastFeedbackError = failure;
  console.error(error);
  const refresh = refreshFeedbackStatus();
  campaignMusic.stop();
  gameplayAudio.stop();
  objectiveSpeech.stop();
  updateCoopPill(undefined, false);
  hideBootLoading();
  controlVersion++;
  playing = false; connected = false; clearMenuKeys(); clearInput();
  if (isGeometryDisplay(display)) display.setPlaying(false);
  const showFailure = (failure: string) => {
    if (document.getElementById('playtest-feedback-modal')) {
      restoreNativeAfterFeedback = true;
      return;
    }
    nativeFrontend.error(failure, staticCampaign);
  };
  if (nativeMode || document.body.dataset.nativeMode === 'pending') {
    showFailure(failure);
    void refresh.then(status => {
      if (!leavingPage && status?.error && status.error !== failure) showFailure(status.error);
    });
    return;
  }
  showMenu(failure);
  element('retry').hidden = false;
}

async function control(action: string, fields: Record<string, unknown> = {}): Promise<void> {
  if (!saveLoading.hidden || (campaignPhase && busy)) return;
  if (action === 'resume' && display instanceof TributeWorldRenderer && display.waitingForGraphics) {
    message.textContent = 'Waiting for graphics to recover…';
    return;
  }
  const spellMutation = action === 'mark_spell' || action === 'cycle_marked_spell';
  const informationMutation = action === 'menu' && (fields.menu_action === 'show_player_information' || fields.menu_action === 'hide_player_information');
  const spellMenuAction = action === 'assign_spell' || (action === 'menu' &&
    (fields.menu_action === 'open_spell_menu' || fields.menu_action === 'close_spell_menu'));
  // The menu appearance is authoritative on the next Rust frame. Do not
  // invalidate that frame while waiting for a separate transport response.
  if (playing && spellMenuAction) {
    // The grid takes over the buttons and pointer deltas, while the carpet
    // continues to use the last steering position.
    padCasts.clear(); mouseCasts.clear(); queuedCasts = 0;
    requestInputFlush(true);
  }
  if (localGame && playing && action === 'menu' && spellMenuAction) {
    localGame.sendControl({action, ...fields});
    return;
  }
  const keepFlightInput = spellMenuAction || spellMutation || action === 'select_spell' || action === 'map' || informationMutation || action === 'toggle_help' || action === 'toggle_flight_assistance' ||
    action === 'toggle_sound' || action === 'toggle_music' || action === 'toggle_speech' || action === 'source_speed' || action === 'source_viewport' || action === 'source_brightness' ||
    action === 'toggle_player_names' || action === 'toggle_icons_map' || action === 'toggle_panel_transparency' || action === 'toggle_flat_shading' ||
    action === 'toggle_reflections' || action === 'toggle_sky' || action === 'toggle_shadows' || action === 'toggle_dynamic_lighting';
  if (spellMutation && spellMutationPending) return;
  if (spellMutation) spellMutationPending = true;
  const isLoadAction = action === 'load' || action === 'load_slot';
  const isSaveAction = action === 'save' || action === 'save_slot';
  if (action === 'pause' || isLoadAction || action === 'reset') {
    clearMenuKeys();
    gameplayAudio.stop();
    if (action === 'pause') campaignMusic.pause(); else campaignMusic.stop();
  }
  if (isLoadAction || action === 'reset') objectiveSpeech.stop();
  controlsPending++; busy = true; controlVersion++;
  let reloadingForSave = false;
  if (isLoadAction) {
    saveLoading.hidden = false;
    if (document.pointerLockElement === canvas) {
      intentionalUnlock = true;
      document.exitPointerLock();
    }
  }
  if (['start', 'pause', 'resume', 'load', 'load_slot', 'reset'].includes(action)) {
    lastArrival = 0; intervals.length = 0;
  }
  if (!keepFlightInput) clearInput(!['pause', 'load', 'load_slot', 'reset'].includes(action));
  try {
    if (isSaveAction && campaignPhase === 'mission_select') await selectCampaignMission();
    const result = await post('/control', { action, ...fields });
    if (action === 'start' || action === 'resume') {
      started = true; playing = true; hideMenu(); canvas.focus();
      if (!polling) { polling = true; void pollFrame(); }
    }
    else if (action === 'pause') { playing = false; showMenu('Paused'); }
    else if (isSaveAction) {
      hasSave = true;
      element<HTMLButtonElement>('load').disabled = false;
      message.textContent = 'Game saved.'; setHint('Game saved.');
    }
    else if (action === 'toggle_speech') showSpeechPreference(result.speech_enabled, result.speech_available);
    else if (action === 'toggle_sound') { gameplayAudio.stop(); objectiveSpeech.stop(); }
    else if (isLoadAction || action === 'reset') {
      if (isLoadAction && !modernRequested) {
        const status = await readStatus();
        if (campaignPhase) {
          // The menu page has no renderer or assets for this saved mission.
          reloadingForSave = true;
          location.reload();
          return;
        }
      }
      history.reset(); playing = result.running === true; showMenu(isLoadAction ? 'Game loaded.' : 'Level restarted.');
      if (playing) hideMenu();
    }
    else if (action === 'menu' && result.phase === 'title') showCampaign(await readStatus());
    if (action !== 'start' && action !== 'resume' && !keepFlightInput && !spellMenuAction && document.pointerLockElement === canvas) {
      intentionalUnlock = true;
      document.exitPointerLock();
    }
    if (isGeometryDisplay(display)) display.setPlaying(playing);
  } catch (error) {
    if (spellMutation) spellMutationPending = false;
    if (informationMutation) informationPending = false;
    // A refused save/selection leaves the existing native owner intact.
    message.textContent = error instanceof Error ? error.message : String(error);
    if (campaignPhase) return;
    if (!playing) showMenu(message.textContent);
    else { setHint(message.textContent); element('hint').hidden = false; }
  }
  finally {
    if (isLoadAction && !reloadingForSave) saveLoading.hidden = true;
    controlsPending--; busy = controlsPending > 0;
  }
  // The menu owns the display now. Consume the worker's final publication
  // once so the paused scene and any subsequent save use the same tick.
  if (staticCampaign && action === 'pause' && connected && !playing) await pollFrame(true);
}

function syncPlayerInformation(): void {
  if (!playing || busy || informationPending || isAbandonVisible() || !nativeMenus.map_open || nativeMenus.spells_open) return;
  if (informationHeld === nativeMenus.player_information_open) return;
  informationPending = true;
  void control('menu', { menu_action: informationHeld ? 'show_player_information' : 'hide_player_information' });
}

let display: IndexedDisplay | GeometryDisplay;
let drawFps = 0;
let packetCount = 0, bytesReceived = 0, lastArrival = 0;
let repeatedFramePolls = 0;
const intervals: number[] = [];
async function pollFrame(forceNative = false): Promise<void> {
  const version = controlVersion;
  const before = performance.now();
  let pollInterval = localRuntime && playing ? 8 : 1000 / 30;
  let bundled = false;
  let readingFallback = false;
  let gotNewFrame = false;
  try {
    // A lifecycle request may be queued behind an input POST. Do not start a
    // read in that window: it can return the previous paused publication after
    // resume has already acknowledged. Older reads are rejected by version.
    if (busy || (nativeMode && nativeFrontend.isActive() && !forceNative)) return;
    const geometry = isGeometryDisplay(display);
    bundled = display instanceof OriginalWorldRenderer || display instanceof TributeWorldRenderer;
    const waitParam = playing && !forceNative && lastFrame ? '&wait=1' : '';
    const endpoint = bundled ? '/world-packet' + (lastFrame ? `?after=${lastFrame.sequence}&generation=${lastFrame.runtimeGeneration}${waitParam}${slotSuffix('&')}` : slotSuffix('?'))
      : (geometry ? '/world-frame' : '/frame') + slotSuffix('?');
    const pushed = bundled && stream?.active ? await stream.next(forceNative ? undefined : lastFrame?.sequence, lastFrame?.runtimeGeneration) : undefined;
    // next() can wake because its socket closed. Give the same seat a fresh
    // stream before issuing any HTTP reads. Otherwise a late terrain timeout
    // can stop a healthy replacement. Failed handshakes retain HTTP and backoff.
    if (pushed) nextStreamAttempt = 0;
    else if (bundled && recoveringSeat()) {
      await openFlightStream();
      if (version !== controlVersion || !connected || streamOpening || stream?.active) return;
    } else if (bundled && hasCoopSlot && playing && !streamOpening && !stream?.active && !stream?.phaseChanged &&
               nextStreamAttempt > 0 && performance.now() >= nextStreamAttempt) {
      // A slow relay can miss the initial three-second handshake. Keep polling
      // and accepting input over HTTP while a single longer retry connects.
      void openFlightStream(25000);
    }
    // An in-flight HTTP snapshot may complete after the stream takes over.
    readingFallback = !pushed && bundled && hasCoopSlot;
    const response = pushed ? undefined : await gameRequest(API + endpoint, { cache: 'no-store', signal: AbortSignal.timeout(10000) });
    if (version !== controlVersion || (readingFallback && stream?.active)) return;
    if (response?.status === 204) {
      if (bundled && response.headers.get('X-Scene-Pending') === '1') {
        // The draw acknowledgment can release a new scene just after this
        // read. Retry briefly without fetching the previous scene again.
        if (version === controlVersion && playing && repeatedFramePolls < 2) {
          pollInterval = 8;
          repeatedFramePolls++;
        }
        return;
      }
      const status = await readStatus();
      // A direct secret entry briefly has no frames while the owner binds the new mission.
      if (version !== controlVersion) return;
      if (status.error && !status.can_refresh_assets) throw new Error(status.error);
      if (status.phase !== 'loading' || status.can_refresh_assets) showCampaign(status);
      return;
    }
    if (response?.status === 503) {
      const status = await readStatus();
      if (version !== controlVersion || (status.can_refresh_assets && showCampaign(status))) return;
      if (status.error) throw new Error(status.error);
    }
    if (response && !response.ok) { await responseJson(response); return; }
    const data = response ? await response.arrayBuffer() : undefined;
    if (readingFallback && stream?.active) return;
    readingFallback = false;
    const publication = pushed?.publication ?? (bundled ? splitWorldPublication(data!) : null);
    const frame = geometry ? decodeWorldFrame(publication?.frame ?? data!) : decodeOriginalFrame(data!);
    if (version !== controlVersion) return;
    if (lastFrame && frame.runtimeGeneration === lastFrame.runtimeGeneration && frame.sequence <= lastFrame.sequence) return;
    repeatedFramePolls = 0;
    const query = '?sequence=' + frame.sequence;
    let state: BridgeState;
    let observationBytes: Uint8Array;
    let modernResponse: Response | null = null;
    if (publication) {
      state = pushed?.state ?? JSON.parse(worldStateDecoder.decode(publication.state)) as BridgeState;
      observationBytes = publication.observation;
    } else {
      const [stateResponse, observationResponse, modern] = await Promise.all([
        fetch(API + '/state' + query + slotSuffix('&'), { cache: 'no-store', signal: AbortSignal.timeout(10000) }),
        fetch(API + '/observation' + query + slotSuffix('&'), { cache: 'no-store', signal: AbortSignal.timeout(10000) }),
        display instanceof ModernWorldRenderer ? fetch(API + '/modern-frame' + query + slotSuffix('&'), { cache: 'no-store', signal: AbortSignal.timeout(10000) }) : Promise.resolve(null),
      ]);
      if (stateResponse.status === 410 || observationResponse.status === 410 || modern?.status === 410) return;
      state = await responseJson<BridgeState>(stateResponse);
      if (!observationResponse.ok) { await responseJson(observationResponse); return; }
      observationBytes = new Uint8Array(await observationResponse.arrayBuffer());
      modernResponse = modern;
    }
    if (version !== controlVersion) return;
    const life = state.hud?.local_player_life;
    if (life !== undefined && previousLife !== undefined && life < previousLife) gamepad.rumble(.12, .62, 160);
    if (life !== undefined) previousLife = life;
    if (lastFrame && frame.sessionGeneration !== lastFrame.sessionGeneration) gamepad.rumble(.18, .08, 200);
    showSpeechPreference(state.speech_enabled, state.speech_available);
    const low = state.resolution_mode === 1;
    const recentered = assistanceSequence !== undefined && state.flight_assistance_sequence !== assistanceSequence;
    assistanceSequence = state.flight_assistance_sequence;
    if (recentered || low !== lowFlightResolution ||
        (lastFrame && frame.sessionGeneration !== lastFrame.sessionGeneration)) {
      flightMouse.clear();
      lowFlightResolution = low;
      requestInputFlush(true);
    }
    applyPreferences(state.preference_keys ?? [], state.map_key, state.invert_mouse, state.mouse_sensitivity);
    if (state.asset_revision !== undefined && loadedAssetRevision !== undefined && state.asset_revision !== loadedAssetRevision) {
      // A native secret entry or a loaded slot can change the mission without a menu.
      const status = await readStatus();
      if (version !== controlVersion || showCampaign(status)) return;
      if (!modernRequested && status.level_id && status.level_id === loadedLevelId &&
          status.asset_revision === state.asset_revision) {
        // A same-mission retry rebinds the native publication and HUD, but
        // retains the already unlocked page and its source world assets.
        clearInput(); clearMenuKeys();
        informationPending = false; spellMutationPending = false;
        gameplayAudio.stop(); objectiveSpeech.stop(); campaignMusic.stop();
        const nextHud = await OriginalHud.load(API);
        const verified = await readStatus();
        if (version !== controlVersion || verified.asset_revision !== state.asset_revision ||
            verified.level_id !== loadedLevelId || showCampaign(verified)) return;
        hud = nextHud; tables = nextHud.tables;
        loadedAssetRevision = state.asset_revision;
        history.reset(); terrainIdentity = ''; lastFrame = null; lastHudState = null;
        inspectionGeneration = ''; inspectedExit = null;
        nativeMenus = { map_open: false, spells_open: false, player_information_open: false };
        return;
      }
      await recorder?.finish();
      connected = false; playing = false;
      if (status.running) sessionStorage.setItem(enterMissionKey, JSON.stringify([status.level_id, status.asset_revision]));
      location.reload(); return;
    }
    const observation = decodeRenderPublication(observationBytes);
    if (observation.runtime_generation !== frame.runtimeGeneration || observation.identity.generation !== frame.sessionGeneration ||
        observation.identity.tick !== frame.tick || BigInt(state.sequence) !== frame.sequence ||
        BigInt(state.runtime_generation) !== frame.runtimeGeneration || BigInt(state.session_generation) !== frame.sessionGeneration || BigInt(state.tick) !== frame.tick)
      throw new Error('The original scene and HUD do not describe the same native frame');
    if (version !== controlVersion) return;
    // Reloading a solo flight (including a graphics change) may take longer
    // than the disconnected pilot's idle timeout. Resume only the first frame.
    if (!lastFrame && isSoloLaunch && !state.coop && state.paused && playing) {
      await post('/control', { action: 'resume' });
      return;
    }
    lastFeedbackTick = frame.tick;
    rememberFeedbackMission(loadedLevelId, campaignPhase ?? (state.paused ? 'paused' : 'playing'));
    updateCoopPill(state.coop !== undefined ? state.coop : undefined, playing && !state.paused);
    const session = `${frame.runtimeGeneration}:${frame.sessionGeneration}:${state.asset_revision ?? 0}`;
    const player = { targetX: state.player_pose.x, targetY: state.player_pose.y };
    if (session !== pingScene?.session) {
      smartPing.cancel();
      lastLocalPing = null;
    }
    const downed = life !== undefined && life < 0;
    pingScene = { session, context: state.ping_context ?? { kind: downed ? 'downed' : 'sky', ...player }, player };
    // MC2 uses castle respawn rather than a knocked-out revive mechanic; never emit a fake REVIVE ME! banner.
    smartPing.setDowned(false, player);
    const audioReady = gameplayAudio.audioContext()?.state === 'running';
    if (audioReady) gameplayAudio.update(state.gameplay_audio ?? [], frame.sessionGeneration.toString(),
      state.asset_revision ?? 0, state.sound_enabled === true, playing && !state.paused, state.sound_volume ?? 0);
    if (audioReady && !modernRequested) campaignMusic.update(state.campaign_music ?? null, state.asset_revision ?? 0,
      state.music_enabled === true, state.music_volume ?? 0, playing && !state.paused);
    // A reconnect can land in the native pause menu, which has its own audio.
    if (audioReady) objectiveSpeech.update(state.objective_speech ?? [], state.asset_revision ?? 0,
      state.sound_enabled === true && state.speech_enabled !== false, state.sound_volume ?? 0);
    spellMutationPending = false;
    informationPending = false;
    const wasMapOpen = nativeMenus.map_open, wasSpellsOpen = nativeMenus.spells_open;
    nativeMenus = state.source_menu_admission ?? { map_open: false, spells_open: false, player_information_open: false };
    const wasAbandonOpen = abandonOpen;
    abandonOpen = state.source_menu_state === 13 || state.source_menu_state === 14;
    element('abandon-dialog').hidden = !(abandonOpen || localAbandonOpen);
    if (abandonOpen && !wasAbandonOpen) {
      clearInput();
      if (nativeMode) nativeFrontend.show(); else element<HTMLButtonElement>('abandon-cancel').focus();
    } else if (nativeMode && wasAbandonOpen && !abandonOpen && !state.paused) nativeFrontend.hide();
    if (nativeMenus.spells_open !== wasSpellsOpen) {
      setHint(controlsHint(nativeMenus.spells_open), true);
      if (!nativeMenus.spells_open) {
        spellFocus = null;
        spellPointerPress = null;
        spellCloseOnRelease = false;
        hud.cancelSpellAssignment();
      }
      if (nativeMenus.spells_open) {
        spellCursor.hidden = false;
        spellCursor.style.left = `${spellCursorX * 100}%`;
        spellCursor.style.top = `${spellCursorY * 100}%`;
      }
    }
    if (nativeMenus.map_open && !wasMapOpen && !(display instanceof ModernWorldRenderer)) updateMapInspectionLabel(null);
    if (!nativeMenus.map_open && wasMapOpen && !(display instanceof ModernWorldRenderer)) {
      inspectedExit = null;
      canvas.setAttribute('aria-label', `${currentLevelName} game view`);
      setHint(controlsHint(), true);
    }
    document.body.dataset.gameMenu = element('touch').dataset.menu = nativeMenus.spells_open ? 'spells' : 'flight';
    document.body.toggleAttribute('data-map-open',nativeMenus.map_open);
    document.body.toggleAttribute('data-standings',nativeMenus.player_information_open);
    element('touch-hand').hidden = !nativeMenus.spells_open;
    element('touch-spells').textContent = nativeMenus.spells_open ? 'Close spells' : 'Spells';
    const source = observation.value;
    spellMenu = { open: nativeMenus.spells_open, hovered_slot: hoveredSlot, hovered_tier: hoveredTier,
      mana: source.player_vitals.mana, wizard_colors: source.spell_menu_wizard_colors,
      panels_opaque: source.spell_menu_panels_opaque, spells: source.player_spells };
    if (nativeMenus.spells_open && !wasSpellsOpen) focusSpell(...spellMenuPoint(freePointer));
    if (nativeMenus.spells_open && spellFocus && !isAbandonVisible() && !quakeConsole.isOpen()) {
      const focus = spellFocus;
      const spell = focus === 'grid'
        ? source.player_spells.find(row => row.menu_slot === hoveredSlot)
        : source.player_spells.find(row => row.hand === focus || row.hand === 'both');
      if (focus !== 'grid' && spell) {
        // The rank selector and keyboard actions must follow the same spell
        // as the guide, even when the pointer is on an equipped hand.
        spellMenu.hovered_slot = hoveredSlot = spell.menu_slot;
        spellMenu.hovered_tier = hoveredTier = spell.menu_help?.selected_tier ?? 0;
      }
      spellGuide.show(spell, hoveredTier, spellMenu.mana);
    } else spellGuide.hide();
    const objectiveSelector = source.objective_secret_announcement_record ??
      (state.objective ? hud.objectiveRecord(state.objective.text_selector, state.objective.is_level_end !== 0) : null);
    const hudState: OriginalHudState = { ...state, levelName: currentLevelName, source_top_status: source.source_top_status,
      hand_selection_flash_ticks: source.player_hand_selection_flash_ticks,
      panels_opaque: source.spell_menu_panels_opaque, objective_selector: objectiveSelector,
      objective_visible: source.objective_textbox_ticks > 0, spell_menu: spellMenu,
      participant_notifications: source.participant_notifications, death_view: source.player_vitals.life < 0,
      player_information: nativeMenus.player_information_open ? source.source_scoreboard : null };
    hud.advanceAbilityNotification({generation: frame.sessionGeneration.toString(), sequence: frame.sequence.toString(),
      assetRevision: state.asset_revision ?? 0, effects: state.campaign_effects ?? [], suppressed: abandonOpen});
    if (state.objective) hudState.level_end = state.objective.is_level_end !== 0;
    const sourceGeneration = `${frame.runtimeGeneration}:${frame.sessionGeneration}`;
    if (sourceGeneration !== inspectionGeneration) { inspectedExit = null; inspectionGeneration = sourceGeneration; }
    if (display instanceof ModernWorldRenderer) hudState.world_map = undefined;
    hudState.exit_inspection_allowed = !!hudState.world_map && nativeMenus.map_open && !nativeMenus.spells_open &&
      state.objective?.is_level_end === 0 && source.objective_textbox_ticks === 0 && !source.exit_sequence_active;
    if (inspectedExit !== null && !hud.exitMarker(hudState, inspectedExit)) {
      inspectedExit = null;
      if (nativeMenus.map_open) updateMapInspectionLabel(null);
    }
    if (livingHud && nativeMenus.map_open) {
      const hasExit = !!hudState.world_map?.entities.some(row => row.help_selector === 83 &&
        hud.exitMarker(hudState,row.subject_entity_index ?? 0) === row);
      if (mapHasExit !== hasExit) {
        mapHasExit = hasExit;
        if (!inspectedExit) updateMapInspectionLabel(null);
      }
    }
    hudState.exit_inspection_subject = inspectedExit;
    lastHudState = hudState;
    const advanceHints = (entities: readonly { entity: number; x: number; y: number }[]) =>
      hud.advanceMapHints(hudState, { generation: sourceGeneration, sequence: frame.sequence.toString(),
        enabled: state.show_help === true, paused: state.paused,
        suppressed: abandonOpen || nativeMenus.spells_open || nativeMenus.player_information_open || source.player_vitals.life < 0 ||
          source.objective_textbox_ticks > 0 || source.exit_sequence_active || state.objective?.is_level_end !== 0,
        player: state.player_pose, entities: [...entities, ...(state.hint_entities ?? [])] });
    // Flight history is independent of map presentation and remains at the
    // correct native revision while the source split map is displayed.
    if (isGeometryDisplay(display)) {
      const worldFrame = frame as WorldFrame;
      if (state.spell_visuals && display instanceof TributeWorldRenderer) {
        const samples=state.spell_visuals;
        if (!Array.isArray(samples) || samples.length>4096*8 || samples.length%8 ||
          samples.some(n=>!Number.isInteger(n)||n<0||n>65535)) throw Error('Invalid spell samples');
        worldFrame.spellVisuals=samples;
        const water = state.recent_meteor_hits;
        if (water !== undefined) {
          if (!Array.isArray(water) || water.length > 4096*6 || water.length%6 ||
              water.some(n => !Number.isInteger(n) || n < 0 || n > 65535)) throw Error('Invalid Meteor contacts');
          worldFrame.recentMeteorHits = water;
        }
        if(state.hud)worldFrame.windHands=[state.hud.left,state.hud.right];
        worldFrame.viewerMana=source.player_vitals.mana;
        if(state.wizard_entities)worldFrame.visibleWizards=state.wizard_entities;
        worldFrame.spellViewer=state.spell_viewer ??
          state.wizard_entities?.find(w=>w.source_slot===(state.hud?.local_player_slot??0))?.entity ?? 0;
      }
      let voxelUpdate: { key: string; projection: VoxelProjection | null } | null = null;
      if (voxelRequested && display instanceof TributeWorldRenderer) {
        const v = state.voxel;
        const key = [worldFrame.runtimeGeneration, worldFrame.sessionGeneration,
          v?.world_generation, v?.revision, v?.content_hash].join('/');
        if (key !== display.voxelKey()) {
          let projection: VoxelProjection | null = null;
          if (v) {
            const res = await gameRequest(API + '/voxel?sequence=' + worldFrame.sequence,
              { cache: 'no-store', signal: AbortSignal.timeout(10000) });
            if (res.status === 410 || version !== controlVersion) return;
            if (!res.ok) throw Error('Native voxel geometry unavailable for this publication');
            projection = await res.json() as VoxelProjection;
            if (String(projection.world_generation) !== String(v.world_generation) ||
                String(projection.revision) !== String(v.revision) || String(projection.content_hash) !== String(v.content_hash))
              throw Error('Voxel geometry and campaign frame disagree');
          }
          if (version !== controlVersion) return;
          voxelUpdate = { key, projection };
        }
      }
      const epoch = `${frame.runtimeGeneration}:${frame.sessionGeneration}:${worldFrame.terrainRevision}`;
      if (epoch !== terrainIdentity) {
        let terrain = pushed?.terrain;
        if (!terrain) {
          const response = await gameRequest(API + '/terrain' + query + slotSuffix('&'), { signal: AbortSignal.timeout(10000) });
          if (response.status === 410) return;
          if (!response.ok) { await responseJson(response); return; }
          terrain = new Uint8Array(await response.arrayBuffer());
        }
        if (version !== controlVersion) return;
        display.updateTerrain(decodeTerrain(terrain));
        terrainIdentity = epoch;
      }
      if (ambience && display instanceof TributeWorldRenderer) {
        const output=gameplayAudio.effectsBus();
        if (output && audioReady && playing && state.sound_enabled && !state.paused && state.sound_volume) {
          display.spellAudio(output);
          ambience.update(output,display.liquidCells(),source.source_camera_pose,display.getState().biome==='cave');
        } else {
          display.spellAudio(null);
          ambience.stop();
        }
      }
      if (state.minimap && state.minimap_visible !== false) hudState.minimap = { ...state.minimap, terrain: display.minimap(source.source_camera_pose) };
      else hudState.minimap = undefined;
      // Living World composites RGB terrain, so a source indexed blend has no scene index to read.
      if (display instanceof TributeWorldRenderer) hudState.minimap_opaque = true;
      if (nativeMenus.map_open) { hudState.minimap = undefined; hudState.top_bar_visible = false; }
      const hasClassicMap = display instanceof OriginalWorldRenderer || display instanceof TributeWorldRenderer;
      if (hasClassicMap && state.source_player_names_visible !== false && state.wizard_entities?.length) {
        const scoreboardBySlot = new Map(source.source_scoreboard.players.map(row => [row.source_slot, row]));
        const spriteByEntity = new Map(worldFrame.sprites.map(row => [row.entity, row]));
        const labels: SorcererWorldLabel[] = [];
        for (const wizard of state.wizard_entities) {
          const sprite = spriteByEntity.get(wizard.entity);
          const score = scoreboardBySlot.get(wizard.source_slot);
          if (!sprite || !score) continue;
          const anchor = projectWorldLabelAnchor(sprite, source.source_camera_pose, source.source_camera_fov, nativeMenus.map_open, state.viewport_size ?? 40);
          if (!anchor) continue;
          const localSlot = state.hud?.local_player_slot ?? 0;
          const life = wizard.source_slot === localSlot ? source.player_vitals.life : wizard.life;
          const maxLife = wizard.source_slot === localSlot ? source.player_vitals.max_life : wizard.max_life;
          labels.push({ entity: wizard.entity, display_name: score.display_name,
            owner_palette_index: score.text_palette_index, life, max_life: maxLife, x: anchor.x, y: anchor.y });
        }
        hudState.world_labels = labels;
      }
      advanceHints(worldFrame.sprites);
      if (display instanceof ModernWorldRenderer) hudState.panels_opaque = true;
      let hudScene: Uint8Array = emptyScene;
      if (nativeMenus.map_open) {
        if (display instanceof TributeWorldRenderer && display.flightHud) display.prepareChart(source.source_camera_pose);
        else if (display instanceof OriginalWorldRenderer || display instanceof TributeWorldRenderer)
          hudScene = display.fullMapTerrain(source.source_camera_pose);
      }
      const instruments = display instanceof TributeWorldRenderer ? display.flightHud : undefined;
      const overlay = hud.compose(hudScene, frame.palette, hudState, hudCoverage, display instanceof OriginalWorldRenderer,
        instruments);
      if (display instanceof ModernWorldRenderer) {
        if (!modernResponse?.ok) throw new Error('This backend has no Modern asset observations; start it with --modern.');
        const modern = decodeModernFrame(await modernResponse.arrayBuffer());
        if (version !== controlVersion) return;
        display.present(worldFrame, source.source_camera_pose, source.source_camera_fov, overlay, hudCoverage, nativeMenus.map_open, playing && !state.paused, modern);
        Object.assign(window, { modernState: modern });
      } else {
        display.present(worldFrame, source.source_camera_pose, source.source_camera_fov,
          overlay, hudCoverage, nativeMenus.map_open, playing && !state.paused,
          display instanceof OriginalWorldRenderer ? hud.geometryPlan() : undefined,
          state.tmap_pixels, state.reflections === true, state.flat_shading === true,
          state.sky !== false, state.viewport_size ?? 40, state.shadows !== false);
      }
      if (voxelUpdate && display instanceof TributeWorldRenderer)
        display.applyVoxels(voxelUpdate.key, voxelUpdate.projection);
    } else {
    const sceneFrame = frame as OriginalFrame;
    const scene = history.compose(sceneFrame, tables);
    let visible = sceneFrame;
    if (nativeMenus.map_open) {
      const mapResponse = await fetch(API + '/world-map' + query, { cache: 'no-store', signal: AbortSignal.timeout(10000) });
      if (mapResponse.status === 410) return;
      if (!mapResponse.ok) { await responseJson(mapResponse); return; }
      visible = decodeOriginalFrame(await mapResponse.arrayBuffer(), 'map');
      if (visible.sequence !== frame.sequence || visible.runtimeGeneration !== frame.runtimeGeneration || visible.sessionGeneration !== frame.sessionGeneration)
        throw new Error('Original map identity differs from the native scene');
    }
    if (version !== controlVersion) return;
    advanceHints([]);
    display.present(hud.compose(nativeMenus.map_open ? visible.indices : scene, visible.palette, hudState), visible.palette);
    }
    // The initial paused preview does not count. Only report after a second
    // presented frame confirms a simulation tick advanced in this mission.
    if ((demoFlight || roomFlight) && playing && !state.paused && !forceNative &&
        presentedRevision !== (loadedAssetRevision ?? 0) && lastFrame &&
        lastFrame.runtimeGeneration === frame.runtimeGeneration && frame.tick > lastFrame.tick &&
        (presentedRevision !== null || !(display instanceof OriginalWorldRenderer || display instanceof TributeWorldRenderer) ||
          performance.getEntriesByName('first-flight-paint', 'mark').length > 0)) {
      presentedRevision = loadedAssetRevision ?? 0;
      completedFlight = false;
      flightEvent(`start.${flightMission}`, 'flight');
    }
    lastFrame = frame;
    gotNewFrame = true;
    Object.assign(window, { originalState: state, originalObservation: observation });
    syncPlayerInformation();
    if (!state.paused) syncSpellMenu();
    if (started && !busy && state.paused && playing) { playing = false; clearMenuKeys(); clearInput(); showMenu('Paused'); }
    const now = performance.now(); if (lastArrival) { intervals.push(now - lastArrival); if (intervals.length > 600) intervals.shift(); }
    lastArrival = now; packetCount++; bytesReceived += publication?.frame.byteLength ?? data!.byteLength;
    const sorted = [...intervals].sort((a,b) => a-b);
    Object.assign(window, { originalMetrics: { gpu: display.gpu, draw_fps: drawFps, runtime: localRuntime ? 'wasm' : 'server', render_tick: frame.tick.toString(),
      runtime_generation: frame.runtimeGeneration.toString(), session_generation: frame.sessionGeneration.toString(),
      sequence: frame.sequence.toString(), scene_revision: ('sceneRevision' in frame ? frame.sceneRevision : frame.terrainRevision).toString(), packets: packetCount,
      received_hz: intervals.length ? intervals.length * 1000 / intervals.reduce((a,b) => a+b, 0) : 0,
      delivery_p95_ms: sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * .95))] ?? 0,
      bytes_received: bytesReceived, source_width: ORIGINAL_WIDTH, source_height: ORIGINAL_HEIGHT,
      display_width: DISPLAY_WIDTH, display_height: DISPLAY_HEIGHT,
      playing, paused: !playing && started } });
  } catch (error) {
    if (version === controlVersion && !(readingFallback && stream?.active)) fail(error);
  } finally {
    if (!forceNative && nativeMode && nativeFrontend.isActive() && stream?.active) polling = false;
    else if (!forceNative && connected && !campaignPhase) {
      const delay = playing && bundled
        ? (repeatedFramePolls ? 8 : 0)
        : Math.max(5, pollInterval - (performance.now() - before));
      if (gotNewFrame && delay === 0) queueMicrotask(() => void pollFrame());
      else window.setTimeout(() => void pollFrame(), delay);
    }
  }
}

let lastSentInput = '', lastInputSentAt = 0;
const INPUT_COALESCE_MS = 12;
function requestInputFlush(immediate = false): void {
  if (!playing || busy) return;
  if (inputBusy) {
    inputFlushQueued = true;
    return;
  }
  const elapsed = performance.now() - lastInputSentAt;
  if (immediate || elapsed >= INPUT_COALESCE_MS) {
    if (inputFlushTimer !== null) { window.clearTimeout(inputFlushTimer); inputFlushTimer = null; }
    void sendInput();
    return;
  }
  if (inputFlushTimer === null) {
    inputFlushTimer = window.setTimeout(() => {
      inputFlushTimer = null;
      void sendInput();
    }, Math.max(1, Math.ceil(INPUT_COALESCE_MS - elapsed)));
  }
}
async function sendInput(): Promise<void> {
  if (recoveringSeat()) return;
  if (!playing || busy || inputBusy) return;
  const landscape = landscapeInput();
  if (landscape && (document.hidden || !document.hasFocus())) return;
  if (inputFlushTimer !== null) { window.clearTimeout(inputFlushTimer); inputFlushTimer = null; }
  const modifiers = menuKeys();
  const cycleModifier = modifiers.next || modifiers.previous || (nativeMenus.map_open && modifiers.information);
  if (cycleModifier) queuedCasts = 0;
  const cast = queuedCasts > 0;
  const click = mouseCasts.sample();
  const trigger = padCasts.sample();
  const wheel = smartPing.wheelOpen;
  const abandonShown = isAbandonVisible();
  const spells = spellPointerActive();
  const fullStop = queuedFullStops > 0 && !abandonShown && !nativeMenus.spells_open;
  if (fullStop) flightMouse.clear();
  const steering = !wheel && !quakeConsole.isOpen() && !abandonShown && !nativeMenus.map_open && !spells && !gamepad.held('x');
  const stick = steering ? flightMouse.sticks(gamepad.axes, invertMouse, gamepad.deadZone, gamepad.digital) : undefined;
  const mouse = flightMouse.sample(invertMouse, lowFlightResolution);
  const command = originalInput(abandonShown || wheel || spells || nativeMenus.map_open ? new Set<string>() : keys,
    mouse.roll, mouse.pitch,
    { selected: !wheel && !abandonShown && !cycleModifier && cast, left: !wheel && !abandonShown && !cycleModifier && !mapMouseChord.isConsumed(0) && (click.left || trigger.left), right: !wheel && !abandonShown && !cycleModifier && !mapMouseChord.isConsumed(2) && (click.right || trigger.right) },
    modernRequested ? undefined : configuredKeys);
  if (stick) {
    if (stick.throttle) command.longitudinal = stick.throttle > 0 ? 'accelerate' : 'decelerate';
    if (stick.strafe) command.lateral = stick.strafe < 0 ? 'negative' : 'positive';
    command.roll_axis = stick.roll;
    command.pitch_axis = stick.pitch;
  }
  const recovery = queuedRecovery && !abandonShown && !nativeMenus.spells_open && !nativeMenus.map_open;
  const allowCast = steering && !cycleModifier;
  if (!allowCast) command.cast_left = command.cast_right = command.cast_selected = false;
  if (abandonShown || wheel || quakeConsole.isOpen() || fullStop) command.roll_axis = command.pitch_axis = 0;
  const useMouse = !stick && command.roll_axis === mouse.roll && command.pitch_axis === mouse.pitch;
  const input = { ...command,
    ...(useMouse ? { steering_observation: mouse.observation } : {}),
    ...(allowCast && (click.leftHeld || trigger.leftHeld) && !mapMouseChord.isConsumed(0) ? { cast_left_held: true } : {}),
    ...(allowCast && (click.rightHeld || trigger.rightHeld) && !mapMouseChord.isConsumed(2) ? { cast_right_held: true } : {}),
    ...(removeCastleStage ? { remove_castle_stage: true } : {}),
    ...(surrenderPlayer ? { surrender_player: true } : {}),
    ...(padObjective ? { show_objective: true } : {}),
    ...(recovery ? { recover_player: true } : {}), ...(fullStop ? { full_stop: true } : {}) };
  const serialized = JSON.stringify(input);
  const now = performance.now();
  const held = input.cast_left_held || input.cast_right_held;
  if (serialized === lastSentInput && ((stream?.active || localRuntime) && !held || now - lastInputSentAt < (held ? 100 : 250)) &&
      !cast && !recovery && !fullStop && !input.cast_left && !input.cast_right &&
      !removeCastleStage && !surrenderPlayer) return;
  removeCastleStage = false;
  surrenderPlayer = false;
  padCasts.consumePresses();
  mouseCasts.consumePresses();
  inputBusy = true;
  try {
    if (stream?.active) {
      // Each message describes a complete command relative to neutral. A key-up
      // or wheel release is independent of any earlier compact command.
      const active = Object.fromEntries(Object.entries(input).filter(([, value]) =>
        value !== false && value !== 0 && value !== 'coast' && value !== 'neutral'));
      stream.send('input', { command: active });
    } else if (localGame) {
      localGame.sendInput(input);
    } else await post('/input', { command: input });
    lastSentInput = serialized;
    lastInputSentAt = performance.now();
    if (cast) queuedCasts = Math.max(0, queuedCasts - 1);
    if (recovery) queuedRecovery = false;
    if (fullStop) queuedFullStops = Math.max(0, queuedFullStops - 1);
    if (input.show_objective) padObjective = false;
  }
  catch (error) {
    fail(error);
  }
  finally {
    inputBusy = false;
    if (inputFlushQueued) {
      inputFlushQueued = false;
      requestInputFlush(true);
    }
  }
}

playButton.addEventListener('click', () => { gameplayAudio.activate(); void control('start'); });
titleMusicButton.addEventListener('click', () => {
  if (!titleMusic.paused) {
    titleMusic.pause();
    return;
  }
  if (!titleMusic.getAttribute('src')) titleMusic.src = staticCampaign ? demoRoot + '/title.' + scoreFormat(titleMusic) : API + '/assets/title-music';
  void titleMusic.play().catch(error => {
    if (campaignPhase === 'title' && error?.name !== 'AbortError')
      message.textContent = 'Menu music could not start. Check the browser’s audio permission and try again.';
  });
});
titleMusic.addEventListener('playing', () => { titleMusicButton.textContent = 'Pause menu music'; });
titleMusic.addEventListener('pause', () => { titleMusicButton.textContent = 'Play menu music'; });
element('campaign-continue').addEventListener('click', () => void advanceCampaign());
element('campaign-enter').addEventListener('click', () => void advanceCampaign());
missionPicker.addEventListener('change', () => campaignArt.select(missionPicker.value));
element('campaign-intro').addEventListener('click', () => void advanceCampaign('play_intro'));
element('campaign-title').addEventListener('click', () => void advanceCampaign('return_title'));
element('campaign-unlock-all').addEventListener('click', () => void advanceCampaign('unlock_all_missions'));
function renderKeyBindings(): void {
  const list = element('settings-keys-list');
  list.replaceChildren();
  PREFERENCE_KEY_SLOTS.forEach((label, slot) => {
    const row = document.createElement('div');
    row.className = 'key-row';
    const name = document.createElement('span');
    name.textContent = label;
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'key-capture';
    button.dataset.slot = String(slot);
    const active = capturingKeySlot === slot;
    button.dataset.capturing = active ? 'true' : 'false';
    button.textContent = active ? 'Press a key…' : (draftKeys[slot] ?? DEFAULT_PREFERENCE_KEYS[slot] ?? '');
    button.setAttribute('aria-label', `${label} key binding`);
    button.addEventListener('click', () => {
      capturingKeySlot = capturingKeySlot === slot ? null : slot;
      element('settings-error').hidden = true;
      renderKeyBindings();
    });
    row.append(name, button);
    list.append(row);
  });
}
element('settings-keys-reset').addEventListener('click', () => {
  draftKeys = [...DEFAULT_PREFERENCE_KEYS];
  capturingKeySlot = null;
  element('settings-error').hidden = true;
  renderKeyBindings();
});
settingsDialog.addEventListener('keydown', event => {
  if (capturingKeySlot === null) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat) return;
  if (event.code === 'Escape') {
    capturingKeySlot = null;
    renderKeyBindings();
    return;
  }
  const bound = domCodeToPreferenceKey(event.code);
  if (!bound) {
    const notice = element('settings-error');
    notice.textContent = `Key "${event.code}" is not supported for binding (press Escape to cancel).`;
    notice.hidden = false;
    return;
  }
  draftKeys[capturingKeySlot] = bound;
  capturingKeySlot = null;
  element('settings-error').hidden = true;
  renderKeyBindings();
});
settingsDialog.addEventListener('cancel', event => {
  if (capturingKeySlot === null) return;
  event.preventDefault();
  capturingKeySlot = null;
  renderKeyBindings();
});
settingsDialog.addEventListener('close', () => { capturingKeySlot = null; });
element('settings').addEventListener('click', () => void (async () => {
  if (busy || settingsDialog.open) return;
  try {
    const { settings } = await readStatus();
    if (!settings) return;
    for (const input of settingsForm.querySelectorAll('input')) {
      const value = settings[input.name];
      if (input.type === 'checkbox') input.checked = value === true;
      else input.value = String(value);
    }
    draftKeys = Array.isArray(settings.keys) && settings.keys.length === PREFERENCE_KEY_SLOTS.length
      ? settings.keys.map(String) : [...DEFAULT_PREFERENCE_KEYS];
    capturingKeySlot = null;
    renderKeyBindings();
    element('settings-error').hidden = true;
    settingsDialog.showModal();
  } catch (error) { message.textContent = String(error); }
})());
element('settings-cancel').addEventListener('click', () => settingsDialog.close());
function renderSaveSlots(slots: NonNullable<BridgeStatus['save_slots']>, canSave: boolean): void {
  slotsList.replaceChildren();
  for (const entry of slots) {
    const row = document.createElement('div');
    row.className = 'slot-row';
    const index = document.createElement('span');
    index.textContent = `#${entry.slot + 1}`;
    const input = document.createElement('input');
    input.type = 'text'; input.maxLength = 24;
    input.value = entry.name || `Slot ${entry.slot + 1}`;
    input.setAttribute('aria-label', `Save slot ${entry.slot + 1} name`);
    const saveBtn = document.createElement('button');
    saveBtn.type = 'button'; saveBtn.textContent = 'Save'; saveBtn.disabled = !canSave;
    saveBtn.addEventListener('click', () => void (async () => {
      element('slots-error').hidden = true;
      try {
        await control('save_slot', { slot: entry.slot, name: input.value });
        const status = await readStatus();
        renderSaveSlots(status.save_slots ?? [], canSave);
      } catch (error) {
        const notice = element('slots-error');
        notice.textContent = error instanceof Error ? error.message : String(error);
        notice.hidden = false;
      }
    })());
    const loadBtn = document.createElement('button');
    loadBtn.type = 'button'; loadBtn.textContent = 'Load'; loadBtn.disabled = !entry.occupied;
    loadBtn.addEventListener('click', () => void (async () => {
      element('slots-error').hidden = true;
      slotsDialog.close();
      await control('load_slot', { slot: entry.slot });
    })());
    row.append(index, input, saveBtn, loadBtn);
    if (entry.occupied) {
      const meta = document.createElement('span');
      meta.className = 'slot-meta';
      const where = entry.phase === 'mission_select' ? 'Campaign map' : levelName(entry.level_id ?? undefined);
      const when = entry.saved_at ? new Date(entry.saved_at * 1000).toLocaleString() : '';
      meta.textContent = when ? `${where} · ${when}` : where;
      row.append(meta);
    }
    slotsList.append(row);
  }
}
element('slots').addEventListener('click', () => void (async () => {
  if (busy || slotsDialog.open) return;
  try {
    const status = await readStatus();
    const canSave = !campaignPhase || campaignPhase === 'mission_select';
    renderSaveSlots(status.save_slots ?? [], canSave);
    element('slots-error').hidden = true;
    slotsDialog.showModal();
  } catch (error) { message.textContent = String(error); }
})());
element('slots-close').addEventListener('click', () => slotsDialog.close());
settingsForm.addEventListener('submit', event => {
  event.preventDefault();
  if (busy) return;
  capturingKeySlot = null;
  const preferences: Record<string, unknown> = Object.fromEntries(Array.from(settingsForm.querySelectorAll('input'), input =>
    [input.name, input.type === 'checkbox' ? input.checked : input.type === 'range' ? input.valueAsNumber : input.value]));
  preferences.keys = [...draftKeys];
  const save = element<HTMLButtonElement>('settings-save');
  save.disabled = true;
  controlsPending++; busy = true; controlVersion++;
  void post('/control', { action: 'save_settings', preferences }).then(async result => {
    settingsDialog.close();
    showSpeechPreference(preferences.speech_enabled, result.speech_available);
    applyPreferences(draftKeys, draftKeys[4] ?? null, preferences.invert_mouse, preferences.mouse_sensitivity);
    if (playing) setHint(controlsHint(nativeMenus.spells_open), true);
    if (campaignPhase === 'title') showCampaign(await readStatus());
  }).catch(error => {
    const notice = element('settings-error');
    notice.textContent = error instanceof Error ? error.message : String(error);
    notice.hidden = false;
  }).finally(() => { save.disabled = false; controlsPending--; busy = controlsPending > 0; });
});
function openLocalAbandonDialog(): void {
  if (busy) return;
  localAbandonOpen = true;
  element('abandon-description').textContent = launchedFromHub
    ? 'Your progress in this mission will be lost and you will return to the Playtest Hub.'
    : 'Your progress in this mission will be lost.';
  const confirmBtn = element<HTMLButtonElement>('abandon-confirm');
  const cancelBtn = element<HTMLButtonElement>('abandon-cancel');
  confirmBtn.disabled = false;
  cancelBtn.disabled = false;
  confirmBtn.textContent = launchedFromHub ? 'Return to Playtest Hub' : 'Abandon mission';
  element('abandon-dialog').hidden = false;
  cancelBtn.focus();
}
function closeLocalAbandonDialog(): void {
  localAbandonOpen = false;
  element('abandon-dialog').hidden = !abandonOpen;
  if (!playing && !curtain.hidden) pauseButton.focus();
}
async function confirmAbandonMission(): Promise<void> {
  const confirmBtn = element<HTMLButtonElement>('abandon-confirm');
  const cancelBtn = element<HTMLButtonElement>('abandon-cancel');
  if (confirmBtn.disabled) return;
  confirmBtn.disabled = true;
  cancelBtn.disabled = true;
  controlsPending++; busy = true; controlVersion++;
  await recorder?.finish();
  playing = false; polling = false;
  clearMenuKeys(); clearInput();
  gameplayAudio.stop(); campaignMusic.stop(); objectiveSpeech.stop();
  if (display && isGeometryDisplay(display)) display.setPlaying(false);
  if (document.pointerLockElement === canvas) {
    intentionalUnlock = true;
    document.exitPointerLock();
  }
  try {
    if (!localRuntime || staticCampaign) {
      await post('/control', { action: 'return_title' });
    }
    localAbandonOpen = false;
    abandonOpen = false;
    element('abandon-dialog').hidden = true;
    if (launchedFromHub && !staticCampaign) {
      leavingPage = true;
      location.assign('/');
      return;
    }
    if (localRuntime && !staticCampaign) {
      leavingPage = true;
      location.reload();
      return;
    }
    showCampaign(await readStatus());
  } catch (error) {
    if (launchedFromHub && !staticCampaign) {
      leavingPage = true;
      location.assign('/');
      return;
    }
    localAbandonOpen = false;
    element('abandon-dialog').hidden = !abandonOpen;
    showMenu(error instanceof Error ? error.message : String(error));
  } finally {
    confirmBtn.disabled = false;
    cancelBtn.disabled = false;
    controlsPending--; busy = controlsPending > 0;
  }
}
element('abandon-cancel').addEventListener('click', () => {
  if (localAbandonOpen) closeLocalAbandonDialog();
  else void control('menu', { menu_action: 'cancel_abandon_confirmation' });
});
element('abandon-confirm').addEventListener('click', () => void confirmAbandonMission());
element('abandon').addEventListener('click', () => openLocalAbandonDialog());
function requestFlightPointerLock(): void {
  // Firefox can report success solely through pointerlockchange and return void.
  void canvas.requestPointerLock?.()?.catch(() => undefined);
}
pauseButton.addEventListener('click', () => {
  gameplayAudio.activate();
  if (!automationInput && document.pointerLockElement !== canvas) requestFlightPointerLock();
  void control('resume');
});
speechButton.addEventListener('click', () => void control('toggle_speech'));
menuButton.addEventListener('click', () => void control(playing ? 'pause' : 'resume'));
for (const id of ['save', 'load', 'reset']) element(id).addEventListener('click', () => void control(id));
element('retry').addEventListener('click', () => location.reload());
element('fullscreen').addEventListener('click', () => {
  if (document.fullscreenElement) void document.exitFullscreen();
  else void element('stage').requestFullscreen().catch(error => { message.textContent = String(error); });
});
const touches = new Map<number, { x: number; y: number }>();
const hudPoint = (x: number, y: number): [number, number] => {
  if (isGeometryDisplay(display)) return display.hudPoint(x, y);
  const rect = canvas.getBoundingClientRect(); return [(x - rect.left) * 640 / rect.width, (y - rect.top) * 480 / rect.height];
};
// Hover and assignment share the HUD hit test, including the raised tier
// panel. Leaving the icons dismisses the guide without changing the selection.
function focusSpell(x: number, y: number) {
  if (!spellMenu) return null;
  const hit = hud.hitTest(x, y, spellMenu);
  spellFocus = hit ? 'grid' : hud.equippedHandAt(x, y, lastHudState);
  if (hit) {
    spellMenu.hovered_slot = hoveredSlot = hit.hoveredSlot;
    spellMenu.hovered_tier = hoveredTier = hit.hoveredTier;
  }
  return hit;
}

function spellMenuPoint(event: Pick<MouseEvent, 'clientX' | 'clientY'>, touch = false): [number, number] {
  if (touch || document.pointerLockElement !== canvas) return hudPoint(event.clientX, event.clientY);
  const rect = canvas.getBoundingClientRect();
  return hudPoint(rect.left + Math.min(spellCursorX * rect.width, rect.width - 1),
    rect.top + Math.min(spellCursorY * rect.height, rect.height - 1));
}

function moveLockedSpellCursor(event: MouseEvent): void {
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  spellCursorX = Math.max(0, Math.min(1, spellCursorX + event.movementX / rect.width));
  spellCursorY = Math.max(0, Math.min(1, spellCursorY + event.movementY / rect.height));
  spellCursor.style.left = `${spellCursorX * 100}%`;
  spellCursor.style.top = `${spellCursorY * 100}%`;
}

function finishSpellPointer(event: MouseEvent): void {
  const press = spellPointerPress;
  if (!press) return;
  spellPointerPress = null;
  lastSpellPointerRelease = { x: event.clientX, y: event.clientY, time: event.timeStamp };
  if (nativeMenus.spells_open && spellMenu) {
    const assignment = hud.releaseSpellAssignment(press.button, ...spellMenuPoint(event, press.touch), spellMenu);
    if (assignment) void control('assign_spell', assignment);
  }
  if (spellCloseOnRelease) {
    spellCloseOnRelease = false;
    closeSpellMenu();
  }
}

canvas.addEventListener('contextmenu', event => {
  event.preventDefault();
  if (!playing || !nativeMenus.spells_open || !spellMenu || event.button !== 2) return;
  // A platform context gesture can report secondary even when the pointer
  // press reported primary. The press owns the hand and the later release.
  if (spellPointerPress) {
    if ((event.buttons & 3) === 0) finishSpellPointer(event);
    return;
  }
  const previous = lastSpellPointerRelease;
  if (busy || (previous && event.timeStamp - previous.time < 500 &&
      event.clientX === previous.x && event.clientY === previous.y)) return;
  const hit = hud.hitTest(...spellMenuPoint(event), spellMenu);
  if (hit?.spellId && hit.tier !== null) {
    lastSpellPointerRelease = { x: event.clientX, y: event.clientY, time: event.timeStamp };
    void control('assign_spell', { spell_id: hit.spellId, tier: hit.tier, hand: 'right' });
  }
});

canvas.addEventListener('pointerdown', event => {
  if (event.button === 1) return;
  if (!playing || isAbandonVisible() || (busy && !informationPending) || consumedCycleButtons.has(event.button)) return;
  gameplayAudio.activate();
  if (spellPointerActive()) {
    event.preventDefault();
    if (!nativeMenus.spells_open || !spellMenu) return;
    if (spellPointerPress || (event.button !== 0 && event.button !== 2)) return;
    const touch = event.pointerType === 'touch';
    const button = event.ctrlKey && event.button === 2 && (event.buttons & 1) ? 0 : event.button;
    spellPointerPress = { id: event.pointerId, button, touch };
    const hit = focusSpell(...spellMenuPoint(event, touch));
    if (menuKeys().mark && hit) {
      const spell = spellMenu.spells.find(row => row.menu_slot === hit.hoveredSlot);
      const hand = spell && markedSpellHand(button, spell.marked_hand);
      if (spell?.acquired && spell.holder_actor !== undefined && spell.menu_artwork && hand)
        void control('mark_spell', { spell_id: spell.id, hand, holder_actor: String(spell.holder_actor) });
      return;
    }
    if (hit) {
      hud.beginSpellAssignment(button, touch ? touchHand : button === 0 ? 'left' : 'right', hit);
    }
    return;
  }
  const modifiers = menuKeys();
  const cycle = markedSpellCycle(event.button, modifiers.next,
    modifiers.previous || (nativeMenus.map_open && modifiers.information));
  if (cycle) {
    event.preventDefault(); consumedCycleButtons.add(event.button);
    mouseCasts.clear();
    queuedCasts = 0;
    requestInputFlush(true);
    void control('cycle_marked_spell', cycle);
    return;
  }
  if (nativeMenus.map_open && !(display instanceof ModernWorldRenderer)) {
    const subject = lastHudState ? hud.exitMarkerAt(lastHudState, ...hudPoint(event.clientX, event.clientY)) : null;
    inspectedExit = subject === inspectedExit ? null : subject;
    const text = inspectedExit && lastHudState ? hud.exitInspectionText(lastHudState, inspectedExit) : null;
    updateMapInspectionLabel(text);
    return;
  }
  canvas.focus();
  if (event.pointerType === 'touch') {
    event.preventDefault(); canvas.setPointerCapture(event.pointerId);
    touches.set(event.pointerId, { x: event.clientX, y: event.clientY }); return;
  }
  // Mouse down also sees the second button of a chord, unlike pointerdown.
  if (event.pointerType !== 'mouse' && mouseCasts.press(event.button, true, false)) requestInputFlush(true);
});
// PointerEvent.pointerdown fires only for the first held mouse button; the
// source map gesture needs the second physical button's mousedown edge too.
canvas.addEventListener('mousedown', event => {
  if (event.button === 1 && canSmartPing()) {
    event.preventDefault();
    smartPing.press('mouse', performance.now());
    return;
  }
  if (!playing || isAbandonVisible() || busy || spellPointerActive() || (event.button !== 0 && event.button !== 2)) return;
  const locked = automationInput || document.pointerLockElement === canvas;
  if (!nativeMenus.map_open && !locked) {
    if (!quakeConsole.isOpen()) requestFlightPointerLock();
    return;
  }
  const modifiers = menuKeys();
  if (mapMouseChord.press(event.button, { mapOpen: nativeMenus.map_open, spellsOpen: nativeMenus.spells_open,
    controlHeld: spellControlHeld, cycleHeld: modifiers.next || modifiers.previous })) {
    event.preventDefault(); padCasts.clear(); queuedCasts = 0;
    mouseCasts.clear();
    void control('map');
    return;
  }
  if (!nativeMenus.map_open && !quakeConsole.isOpen() && !smartPing.wheelOpen &&
      !spellControlHeld && !modifiers.next && !modifiers.previous && !consumedCycleButtons.has(event.button) &&
      mouseCasts.press(event.button, locked)) queueMicrotask(() => requestInputFlush(true));
});
canvas.addEventListener('pointermove', event => {
  const prior = touches.get(event.pointerId);
  if (!prior || !playing) return;
  if (spellPointerActive()) { touches.delete(event.pointerId); return; }
  steer(event.clientX - prior.x, event.clientY - prior.y);
  prior.x = event.clientX; prior.y = event.clientY;
});
canvas.addEventListener('pointerup', event => touches.delete(event.pointerId));
canvas.addEventListener('pointercancel', event => touches.delete(event.pointerId));
let hadPointerLock = false;
document.addEventListener('pointerlockchange', () => {
  const locked = document.pointerLockElement === canvas;
  canvas.dataset.pointerLocked = String(locked);
  // Lock requests complete asynchronously, including across a mission boundary.
  if (locked && campaignPhase && !playing) document.exitPointerLock();
  if (!locked && hadPointerLock) { mapMouseChord.clear(); clearInput(); }
  if (!locked && hadPointerLock && playing && !intentionalUnlock) {
    if (nativeMenus.spells_open || spellControlHeld) {
      clearMenuKeys();
      closeSpellMenu();
    } else if (!busy) void control('pause');
  }
  intentionalUnlock = false;
  hadPointerLock = locked;
});
const releaseButton = (event: MouseEvent): void => {
  consumedCycleButtons.delete(event.button);
  if (mouseCasts.release(event.button)) requestInputFlush(true);
};
// Cancelling pointerdown in the spell menu can suppress the compatibility mouseup.
window.addEventListener('pointerup', event => {
  releaseButton(event);
  if (spellPointerPress?.id === event.pointerId) finishSpellPointer(event);
});
window.addEventListener('pointercancel', event => {
  smartPing.cancel(); mapMouseChord.clear(); clearInput();
  cancelSpellDrag();
  releaseButton(event);
});
window.addEventListener('mouseup', event => {
  if (event.button === 1) finishSmartPing('mouse', performance.now());
  releaseButton(event);
  mapMouseChord.release(event.button);
});
canvas.addEventListener('pointerleave', () => {
  if (document.pointerLockElement === canvas) return;
  freePointer.clientX = freePointer.clientY = NaN;
  spellFocus = null;
});
window.addEventListener('pointermove', event => {
  if (!playing) return;
  if (event.pointerType === 'mouse' && document.pointerLockElement !== canvas) {
    freePointer.clientX = event.clientX;
    freePointer.clientY = event.clientY;
  }
  if (!spellPointerActive()) return;
  if (document.pointerLockElement === canvas && event.pointerType === 'mouse') moveLockedSpellCursor(event);
  if (!nativeMenus.spells_open || !spellMenu) return;
  focusSpell(...spellMenuPoint(event, event.pointerType === 'touch'));
});
window.addEventListener('mousemove', event => {
  if (mouseCasts.reconcile(event.buttons)) requestInputFlush(true);
  if (smartPing.wheelOpen) {
    pingMouseX = Math.max(-80, Math.min(80, pingMouseX + event.movementX));
    pingMouseY = Math.max(-80, Math.min(80, pingMouseY + event.movementY));
    smartPing.aim(pingMouseX / 80, pingMouseY / 80);
    return;
  }
  // A locked mouse event can omit modifier flags. Keyup and focus/lock
  // loss handle release independently of the pointer's button state.
  if (spellPointerPress && (event.buttons & 3) === 0) cancelSpellDrag();
  if (playing && !spellPointerActive() && document.pointerLockElement === canvas) {
    steer(event.movementX, event.movementY);
  }
});
canvas.addEventListener('wheel', event => {
  if (!playing || document.pointerLockElement !== canvas) return;
  if (spellPointerActive()) { event.preventDefault(); return; }
  if (busy || nativeMenus.map_open ||
      smartPing.wheelOpen || quakeConsole.isOpen() || isAbandonVisible() || event.ctrlKey) return;
  event.preventDefault();
  const scale = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? canvas.clientHeight : 1;
  steer(event.deltaX * scale, event.deltaY * scale);
}, { passive: false });
function cancelSpellDrag(): void {
  spellPointerPress = null;
  hud?.cancelSpellAssignment();
  if (spellCloseOnRelease) {
    spellCloseOnRelease = false;
    closeSpellMenu();
  }
}
window.addEventListener('keydown', event => {
  if (!saveLoading.hidden) return;
  if (campaignPhase || !started || settingsDialog.open || slotsDialog.open || quakeConsole.isOpen() || (nativeMode && nativeFrontend.isActive()) || event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement) return;
  if (event.code === 'KeyF' && !event.altKey && !event.ctrlKey && !event.metaKey && canSmartPing()) {
    event.preventDefault();
    if (!event.repeat) smartPing.press('keyboard', performance.now());
    return;
  }
  if (event.code === 'Escape' && smartPing.wheelOpen) {
    event.preventDefault();
    smartPing.cancel();
    return;
  }
  if (isAbandonVisible()) {
    if (event.code === 'Escape') {
      event.preventDefault();
      if (!event.repeat) {
        if (localAbandonOpen) closeLocalAbandonDialog();
        else void control('menu', { menu_action: 'cancel_abandon_confirmation' });
      }
    }
    return;
  }
  if (event.code === 'Escape' && playing && (nativeMenus.spells_open || spellControlHeld || touchSpellMenuOpen)) {
    event.preventDefault();
    if (!event.repeat) { clearMenuKeys(); closeSpellMenu(); }
    return;
  }
  if (nativeMenus.spells_open && ['ArrowLeft', 'ArrowRight', 'Enter', 'NumpadEnter'].includes(event.code)) {
    event.preventDefault();
    if (!event.repeat && !busy && !spellPointerPress) {
      if (event.code === 'ArrowLeft') stepSpellTier(-1);
      else if (event.code === 'ArrowRight') stepSpellTier(1);
      else assignHoveredSpell(event.shiftKey ? 'right' : 'left');
    }
    return;
  }
  if (!modernRequested) {
    const displayAction = sourceDisplayShortcut(event.code, event.shiftKey, event.altKey, event.repeat);
    if (displayAction) {
      event.preventDefault();
      if (!nativeMenus.spells_open && !busy) void control(displayAction);
      return;
    }
    const viewportDirection = sourceViewportShortcut(event.code, event.altKey, event.ctrlKey, event.repeat, configuredKeys);
    if (viewportDirection) {
      event.preventDefault();
      if (playing && !nativeMenus.spells_open && !busy) void control('source_viewport', { direction: viewportDirection });
      return;
    }
  }
  if (!modernRequested && event.code === 'F1' && !event.shiftKey && !event.altKey) {
    event.preventDefault();
    if (!event.repeat) void control('toggle_help');
    return;
  }
  if (!modernRequested && event.code === 'F2' && !event.shiftKey && !event.altKey) {
    event.preventDefault();
    if (!event.repeat) void control('toggle_flight_assistance');
    return;
  }
  if (!modernRequested && event.code === 'F3' && !event.shiftKey && !event.altKey) {
    event.preventDefault();
    if (!event.repeat && playing && !busy) void control('source_speed');
    return;
  }
  if (!modernRequested && event.code === 'F4' && !event.shiftKey && !event.altKey) {
    event.preventDefault();
    if (!event.repeat && !busy && !speechButton.disabled) void control('toggle_speech');
    return;
  }
  if (!modernRequested && (event.code === 'F5' || event.code === 'F6')) {
    event.preventDefault();
    const action = sourceAudioShortcut(event.code, event.shiftKey, event.altKey, event.repeat);
    if (action && !nativeMenus.spells_open && !busy) void control(action);
    return;
  }
  if (!modernRequested && event.code === 'F7') {
    event.preventDefault();
    if (!event.repeat && !event.shiftKey && !event.altKey && !busy) void control('source_brightness');
    return;
  }
  if (event.code === 'Escape' || event.code === 'KeyP') {
    event.preventDefault();
    if (!event.repeat && !busy) void control(playing ? 'pause' : 'resume');
    return;
  }
  if (!playing && event.code !== 'F5') return;
  if (!modernRequested && event.code === 'Backspace') {
    event.preventDefault();
    if (!event.repeat && playing && !nativeMenus.spells_open) { queuedFullStops = Math.min(4, queuedFullStops + 1); requestInputFlush(true); }
    return;
  }
  heldMenuKeys.add(event.code);
  const modifiers = menuKeys();
  gameplayAudio.activate();
  const mapKey = modernRequested ? event.code === 'Tab' || event.code === configuredMapCode : sourceMapKey(event.code, configuredMapCode);
  if (mapKey || (!modernRequested && configuredKeys.slice(5, 10).includes(event.code)) ||
      ['Space','ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Escape','F5','AltLeft','AltRight'].includes(event.code)) event.preventDefault();
  if (mapKey && mapGestureAdmitted({ mapOpen: nativeMenus.map_open, spellsOpen: nativeMenus.spells_open,
    controlHeld: modifiers.spells, cycleHeld: modifiers.next || modifiers.previous })) {
    if (!event.repeat && !busy) void control('map');
    return;
  }
  const keyAdded = !keys.has(event.code);
  keys.add(event.code);
  if (event.repeat) return;
  let immediateInput = keyAdded;
  if (!modernRequested && playing && event.code === 'KeyK' && event.shiftKey && !event.altKey) { surrenderPlayer = true; immediateInput = true; }
  if (!modernRequested && playing && event.code === 'KeyL' && event.shiftKey && !event.altKey &&
      lastHudState?.source_top_status?.castle_rows.length) { removeCastleStage = true; immediateInput = true; }
  if (event.code === 'Space') {
    if (modernRequested) { queuedCasts = Math.min(4, queuedCasts + 1); immediateInput = true; }
    else if (!nativeMenus.spells_open && !nativeMenus.map_open) { queuedRecovery = true; immediateInput = true; }
  }
  if (modifiers.spells && !spellControlHeld) { spellControlHeld = true; spellCloseOnRelease = false; void control('menu', { menu_action: 'open_spell_menu' }); }
  else if (immediateInput) requestInputFlush(true);
  informationHeld = modifiers.information; syncPlayerInformation();
  if (modernRequested && !isCoop && !activeCoop && event.code === 'F5') void control('save');
});
window.addEventListener('keyup', event => {
  if (event.code === 'KeyF') finishSmartPing('keyboard', performance.now());
  if (keys.delete(event.code)) requestInputFlush(true);
  heldMenuKeys.delete(event.code);
  const modifiers = menuKeys();
  informationHeld = modifiers.information; syncPlayerInformation();
  if (spellControlHeld && !modifiers.spells) releaseSpellKey();
});
window.addEventListener('blur', () => { clearMenuKeys(); clearInput(); if (playing && !isCoop) void control('pause'); });
window.addEventListener('pagehide', () => { objectiveSpeech.stop(); campaignMusic.stop(); gameplayAudio.stop(); leavingPage = true; connected = false; playing = false; clearInput(); stream?.close(); });
document.addEventListener('visibilitychange', () => { if (document.hidden) { clearMenuKeys(); mapMouseChord.clear(); clearInput(); if (playing && !leavingPage && !isCoop) void control('pause'); } });
element('touch-map').addEventListener('click', () => void control('map'));
element('touch-hand').addEventListener('click', () => { touchHand = touchHand === 'left' ? 'right' : 'left'; element('touch-hand').textContent = touchHand === 'left' ? 'Left hand' : 'Right hand'; });
element('touch-spells').addEventListener('click', () => {
  if (!playing || busy) return;
  if (nativeMenus.spells_open || touchSpellMenuOpen) {
    clearMenuKeys();
    closeSpellMenu();
  } else {
    touchSpellMenuOpen = true;
    void control('menu', { menu_action: 'open_spell_menu' });
  }
});
for (const button of legacyPage.content.querySelectorAll<HTMLButtonElement>('[data-key],[data-cast]')) {
  button.addEventListener('pointerdown', event => {
    event.preventDefault(); button.setPointerCapture(event.pointerId);
    if (button.dataset.key) keys.add(button.dataset.key); else { keys.add('Space'); queuedCasts = Math.min(4, queuedCasts + 1); }
    requestInputFlush(true);
  });
  const release = () => { if (button.dataset.key) keys.delete(button.dataset.key); else keys.delete('Space'); requestInputFlush(true); };
  button.addEventListener('pointerup', release); button.addEventListener('pointercancel', release);
}

// Keep the worker, Rust session, and local disc open when the console
// changes the presentation. Replacing the page would discard all three.
async function changeCampaignLook(mode: VisualPreset): Promise<void> {
  if (busy || !started || campaignPhase || mode === activeVisualPreset) return;
  if (!['indexed', 'tribute', 'repainted'].includes(mode)) throw new Error('Unsupported campaign look');
  controlsPending++; busy = true; controlVersion++;
  const resume = playing;
  try {
    if (resume) await post('/control', { action: 'pause' });
    playing = false; polling = false;
    gameplayAudio.stop(); campaignMusic.pause();
    if (display instanceof TributeWorldRenderer || display instanceof OriginalWorldRenderer) display.dispose();
    tributeRequested = mode === 'tribute';
    ambience = tributeRequested ? new LivingAmbience() : undefined;
    livingHud = tributeRequested && launchParams.get('hud') !== 'classic';
    artMode = mode === 'repainted' ? 'repainted' : undefined;
    document.body.toggleAttribute('data-living-hud', livingHud);
    document.body.dataset.presentation = artMode ?? (tributeRequested ? 'tribute' : 'original');
    activeVisualPreset = mode;
    history.reset(); terrainIdentity = ''; lastFrame = null; lastHudState = null;
    const status = await readStatus();
    await enterGameplay(status, resume, resume && nativeMode);
    const url = new URL(location.href);
    url.searchParams.set('visual', mode);
    window.history.replaceState(null, '', url);
  } finally { controlsPending--; busy = controlsPending > 0; }
}

function flightArt(voxel = false, tracker?: AssetProgressTracker): FlightArtLoader {
  return async (manifest, blob, size, onTerrain) => {
    try {
      return await loadVisualPack(manifest, blob, size, voxel ? tracker : undefined, {
        livingWorld: true, onTerrain, sourceBillboards: !voxel && manifest.map_type === 2,
      });
    } catch (error) {
      console.warn('Using source terrain because the Living World art pack could not load.', error);
      return undefined;
    }
  };
}

async function prepareFlightDisplay(
  status: BridgeStatus, selectedArt: typeof artMode, nightSpire: boolean, tracker: AssetProgressTracker, local?: Map<string, ArrayBuffer>,
): Promise<void> {
  const number = status.mission_number ?? 1;
  const atlas = owner && number > 5 ? owner.catalog.bindings[number - 1] : number;
  const base = staticCampaign ? demoRoot + '/' + atlas : API;
  if (status.renderer === 'geometry') {
    document.body.dataset.renderer = 'geometry';
    // The slot is assigned and the match is live. Receive its first snapshot
    // while the local renderer finishes preparing the selected world.
    const sharedStream = hasCoopSlot && !modernRequested && !localRuntime && typeof DecompressionStream !== 'undefined'
      ? openFlightStream() : undefined;
    if (modernRequested) {
      message.textContent = `Loading the ${currentLevelName} models and environment…`;
      display = await ModernWorldRenderer.load(canvas, API);
    } else if (tributeRequested || voxelRequested) {
      message.textContent = `Loading ${currentLevelName} atmosphere and terrain…`;
      const ready = roomScene;
      roomScene = undefined;
      let scene = await ready?.scene;
      if (scene && (ready?.token !== status.world_token || voxelRequested)) {
        scene.dispose();
        scene = undefined;
      }
      display = scene ?? await TributeWorldRenderer.load(canvas, staticCampaign ? base + '/base' : API, voxelRequested, tracker,
        staticCampaign ? async () => undefined : status.visual_pack === false ? undefined :
        flightArt(voxelRequested, tracker), local?.get('render/base/world-assets/blob'), local?.get('render/base/world-assets/manifest'));
      const flight = display;
      let interrupted = false;
      flight.onGraphicsLoss = lost => {
        if (leavingPage || display !== flight) return;
        // Only the local pilot can pause here. A graphics reset in one
        // browser must never suspend a shared game for the other pilots.
        const shared = (isCoop && !isSoloLaunch) ||
          (activeCoop !== null && (activeCoop.human_count ?? activeCoop.player_count) > 1);
        if (lost && playing) {
          clearMenuKeys();
          clearInput();
          if (shared) { showPingBanner('Waiting for graphics to recover…'); return; }
          interrupted = true;
          void control('pause').then(() => {
            if (display !== flight || playing || curtain.hidden) return;
            message.textContent = flight.waitingForGraphics
              ? 'Paused while graphics recover…' : 'Graphics restored. Ready to resume.';
          });
        }
        if (!lost && interrupted) {
          if (!playing && !curtain.hidden) message.textContent = 'Graphics restored. Ready to resume.';
          interrupted = false;
        }
      };
      display.onDrawRate = (fps, simHz) => {
        drawFps = fps;
        const counter = element('fps');
        const snap = (display as TributeWorldRenderer).getState();
        const tier = snap.quality === 'laptop' ? 'Laptop' : 'Ultra';
        counter.textContent = simHz > 0
          ? `${Math.round(simHz)} sim · ${Math.round(fps)} fps · ${tier}`
          : `${Math.round(fps)} fps · ${tier}`;
        counter.hidden = !playing || (tributeRequested && launchParams.get('fps') !== '1');
      };
    } else {
      display = await OriginalWorldRenderer.load(canvas, base, selectedArt, {
        pack: status.visual_pack,
        legacy: !staticCampaign && nightSpire && !!rawVisualMode && (selectedArt !== 'repainted' || !!status.legacy_repaint),
        local: !!rawVisualMode,
      }, tracker, local?.get('render/world-assets/blob'), local?.get('render/world-assets/manifest'));
      display.onDrawRate = (fps, simHz) => {
        drawFps = fps;
        const counter = element('fps');
        counter.textContent = simHz > 0 ? `${Math.round(simHz)} sim · ${Math.round(fps)} fps` : `${Math.round(fps)} fps`;
        counter.hidden = !playing;
      };
    }
    display.setResolutionScale(scaleMode === 'auto' ? 'auto' : Number(scaleMode));
    if (display instanceof OriginalWorldRenderer || display instanceof TributeWorldRenderer) {
      if (!localRuntime && typeof DecompressionStream !== 'undefined') {
        await (sharedStream ?? openFlightStream());
      }
      display.onTmapDraw = draw => {
        if (!connected || leavingPage || (hasCoopSlot && coopSlot !== 0)) return;
        const data = {action: 'tmap_draw', runtime_generation: draw.runtimeGeneration.toString(),
          ...(latestFeedbackStatus?.tmap_receipt_sequence ? {draw_sequence: draw.sequence.toString()} : {}),
          session_generation: draw.sessionGeneration.toString(), tick: draw.tick.toString(),
          yaw: draw.yaw, selectors: draw.selectors};
        if (localGame) localGame.sendControl(data);
        else if (stream?.active) stream.send('control', data);
        else void post('/control', data).catch(fail);
      };
    }
    display.onError = fail;
  } else display = new IndexedDisplay();
}

let inputTimer: number | undefined;
async function enterGameplay(status: BridgeStatus, resume = true, resumeAfterSwap = false): Promise<void> {
  hasSave = status.has_save === true;
  hasSaveSlots = Boolean(status.save_slots?.length);
  showSpeechPreference(status.speech_enabled, status.speech_available);
  const bootKeys = status.preference_keys?.length ? status.preference_keys
    : (Array.isArray(status.settings?.keys) ? status.settings.keys : []);
  applyPreferences(bootKeys, undefined, status.settings?.invert_mouse, status.settings?.mouse_sensitivity);
  if (!modernRequested) element('cast-keys').textContent =
    'Mouse buttons cast · Space recovers · F / Middle Click / D-Pad Right for wingman orders';
  speechButton.hidden = localRuntime;
  flightMission = status.mission_number ?? 0;
  loadedAssetRevision = status.asset_revision;
  loadedLevelId = status.level_id ?? null;
  currentLevelName = levelName(status.level_id);
  const nightSpire = status.level_id === 'level.magic_carpet_2.night_spire';
  const selectedArt = !rawVisualMode && status.renderer === 'indexed' ? undefined : artMode;
  if (!rawVisualMode && !selectedArt) {
    activeVisualPreset = 'indexed';
    document.body.dataset.presentation = 'original';
  }
  const presentationName = voxelRequested ? 'Voxel' : tributeRequested ? 'Living World' : selectedArt === 'upscaled' ? 'Upscaled' : selectedArt === 'repainted' ? 'Repainted' : staticCampaign ? 'Classic' : localRuntime ? 'Original WASM' : modernRequested ? 'Modern' : 'Original';
  activeCoop = status.coop ?? null;
  document.title = activeCoop
    ? `Magic Carpet II · ${formatCoopPill(activeCoop)} · ${currentLevelName}`
    : `Magic Carpet II · ${presentationName} ${currentLevelName}`;
  curtain.querySelector('h2')!.textContent = `${presentationName} · ${currentLevelName}`;
  playButton.textContent = `Play ${currentLevelName}`;
  canvas.setAttribute('aria-label', `${currentLevelName} game view`);
  if (indexedRequested && status.renderer !== 'indexed') throw new Error('Original visual requires the indexed bridge');
  if (selectedArt && status.renderer !== 'geometry') throw new Error(`${presentationName} visual requires the geometry bridge`);
  const loadTitle = `${currentLevelName} · ${presentationName}`;
  if (staticCampaign) {
    if (!canvas.getContext('webgl2', {alpha: tributeRequested && TributeWorldRenderer.wantsWebGPU(), antialias: false, powerPreference: 'high-performance'}))
      throw new Error('WebGL 2 is unavailable. Enable graphics acceleration and restart your browser, or try the desktop player.');
    meter?.wait('mission');
  } else showBootLoading(loadTitle, 'Downloading world assets…', 8, 'Transferring compressed mission data…');
  const tracker = new AssetProgressTracker(snap => { if (!staticCampaign) updateBootProgress(loadTitle, snap); });
  // Both resource sets are immutable for this mission revision. Start the
  // HUD transfer while the world downloads and the graphics driver compiles.
  const number = status.mission_number ?? 1;
  const local = preparedArt?.mission === number ? preparedArt.files
    : owner && number > 5 ? entries(await missionChanges(owner, number)) : undefined;
  preparedArt = undefined;
  const readyHud = roomScene && roomScene.token === status.world_token ? roomScene.hud : undefined;
  const [, loadedHud] = await Promise.all([
    prepareFlightDisplay(status, selectedArt, nightSpire, tracker, local),
    readyHud ? readyHud.then(prepared => prepared ?? OriginalHud.load(API))
      : OriginalHud.load(staticCampaign ? demoRoot + '/' + number : API, local),
  ]);
  if (!staticCampaign) showBootLoading(loadTitle, 'Preparing flight…', 96, 'Almost ready…');
  hud = loadedHud;
  tables = hud.tables;
  if (display instanceof ModernWorldRenderer) {
    polling = true; await pollFrame();
    if (!connected) return;
    await display.ready;
  }
  hideBootLoading();
  playButton.disabled = false; message.textContent = modernRequested ? 'The world is ready.' : 'The original world is ready.';
  window.clearInterval(inputTimer);
  inputTimer = window.setInterval(() => {
    void sendInput();
  }, 1000 / 30);
  if (isCoop) {
    started = true; playing = true; hideMenu();
    updateCoopPill(status.coop ?? null, true);
    if (isGeometryDisplay(display)) display.setPlaying(true);
    if (!polling) { polling = true; void pollFrame(); }
    return;
  }
  if (nativeMode) {
    // Only undo the pause we requested for a live graphics change. Loading
    // a saved mission and changing graphics while paused must stay paused.
    if (resumeAfterSwap && (status.phase === 'paused' || status.paused)) {
      await post('/control', {action: 'resume'});
      status = await readStatus();
    }
    if (status.phase === 'paused' || status.paused) {
      started = true; playing = false;
      await pollFrame(true);
      if (connected) nativeFrontend.show();
    }
    else if (status.running) {
      started = true; playing = true; hideMenu();
      if (!polling) { polling = true; void pollFrame(); }
    } else await control('start');
    return;
  }
  if (staticCampaign) {
    if (resume) await control('start');
    else { showMenu('Paused'); void pollFrame(true); }
    return;
  }
  const enter = sessionStorage.getItem(enterMissionKey);
  sessionStorage.removeItem(enterMissionKey);
  if (enter && enter === JSON.stringify([status.level_id, status.asset_revision])) {
    if (modernRequested || localRuntime) await control('start');
    else {
      // The previous page had the click that selected the mission. This
      // document needs its own click before it can start the game's audio.
      message.textContent = 'Mission ready. Select Play to start flight and sound.';
      playButton.focus();
    }
  }
}

async function boot(): Promise<void> {
  const opening = staticCampaign ? startOpening() : undefined;
  try {
    if (opening) {
      document.body.append(titleMusic);
      await opening.buffered;
      if (tributeRequested) primeFlightMaterials('night');
    }
    let status: BridgeStatus | null = null;
    if (roomFlight) flightEvent('', 'module');
    if (isCoop) showBootLoading(
      isSoloLaunch ? 'Magic Carpet II' : `Room ${coopCode}`,
      isSoloLaunch ? 'Preparing mission…' : `Joining as Wizard ${(coopSlot ?? 0) + 1}…`,
      10,
      isSoloLaunch ? 'Loading selected mission…' : 'Joining the game…',
    );
    let soloStarted = false;
    for (let attempt = 0; attempt < 600; attempt++) {
      status = await readStatus();
      if (isCoop) {
        if (status.error) throw new Error(status.error);
        if (soloLaunch && !localRuntime && !soloStarted && status.ready && status.phase !== 'playing') {
          soloStarted = true;
          const res = await fetch(API + '/coop/start' + slotSuffix('?'), {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              code: 'SOLO',
              map: soloMap ?? '1',
              human_count: 1,
              wingmen: soloWingmen,
            }),
            signal: AbortSignal.timeout(180000),
          });
          await responseJson(res);
          continue;
        }
        if (status.ready && (status.phase === 'playing' ||
            (isSoloLaunch && !status.coop && status.phase === 'paused'))) break;
      } else if (status.can_refresh_assets || (status.ready && !(status.phase === 'loading' && status.running))) {
        break;
      }
      if (status.error) throw new Error(status.error);
      await new Promise(resolve => window.setTimeout(resolve, 300));
    }
    if (!status?.ready && !status?.can_refresh_assets) throw new Error('The original game did not finish loading.');
    nativeMode = !isCoop && status.native_frontend === true;
    if (staticCampaign && !nativeMode) throw new Error('This build is missing the campaign frontend.');
    if (nativeMode) document.body.dataset.nativeMode = 'active';
    else {
      element('stage').append(legacyStage.content);
      document.body.append(legacyPage.content);
      delete document.body.dataset.nativeMode; nativeCanvas.hidden = true;
    }
    inputSequence = status.next_sequence ?? 0;
    connected = true;
    if (!localRuntime && launchParams.has('ai_tier')) {
      await post('/control', { action: 'ai_setup', mod: launchParams.get('ai_mod') ?? '',
        tier: launchParams.get('ai_tier'), wingmen: Number(launchParams.get('wingmen') ?? '0') });
    }
    const visualModeButton = element<HTMLButtonElement>('visual-mode');
    visualModeButton.textContent = (tributeRequested || voxelRequested) ? 'Switch to Classic Look' : 'Switch to Rebooted Visuals';
    visualModeButton.addEventListener('click', async () => {
      if (staticCampaign) {
        await changeCampaignLook(tributeRequested ? 'indexed' : 'tribute');
        visualModeButton.textContent = tributeRequested ? 'Switch to Classic Look' : 'Switch to Living World';
        return;
      }
      const next = new URL(location.href);
      if (tributeRequested || voxelRequested) next.searchParams.set('visual', 'indexed');
      else next.searchParams.set('visual', 'tribute');
      if (landscapeInput()) {
        clearInput();
        await requestTail;
      }
      leavingPage = true;
      location.href = next.toString();
    });
    const menuStyleButton = element<HTMLButtonElement>('menu-style');
    menuStyleButton.addEventListener('click', () => {
      const next = document.body.dataset.menuStyle === 'og' ? 'launcher' : 'og';
      document.body.dataset.menuStyle = next;
      menuStyleButton.textContent = next === 'og' ? 'Launcher Menu' : 'OG Menu';
      if (campaignPhase === 'title' && next === 'og') startupMenu.start();
      else startupMenu.stop();
    });
    // The hub's Play click may already permit playback on this origin.
    // Direct links and stricter browsers can start on any ordinary game input.
    if (hubCampaign) unlockAudio();
    for (const event of ['pointerdown', 'pointerup', 'keydown']) {
      window.addEventListener(event, unlockAudio, { capture: true, passive: true });
    }
    if (opening) await opening.done;
    if (showCampaign(status, hubCampaign)) { hideBootLoading(); return; }
    await enterGameplay(status);
  } catch (error) {
    // A failed background startup can precede the end of the opening.
    // Let the film release its overlay before displaying the retry prompt.
    if (opening) await opening.done;
    fail(error);
  }
}
void boot();
