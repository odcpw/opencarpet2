import type { JoystickPreferences } from './gamepad';
import { LocalFlightInput } from './original-local-input';
import { LocalFrontend, frontendReply } from './original-local-frontend';
import { LocalAudio } from './original-local-audio';
import { LocalSpeech } from './original-local-speech';
import type { SpeechSegment } from './original-speech';
import { decodeRenderPublication } from './render-publication';
import { OriginalWasi, parseLayout, type Layout, type MissionInputs } from './original-wasi';

export type LocalReply = { status?: number; body?: ArrayBuffer | string; headers?: Record<string, string> };
type Command = Record<string, unknown>;
type MenuAdmission = { action: string; admitted: boolean; map_open: boolean; spells_open: boolean; player_information_open: boolean };
type Identity = {
  generation: number | string;
  mode: string;
  session: { generation: number | string; tick: number | string; session_id: string } | null;
  active_runtime_flow?: { bound_level_id: string };
  source_speed_index?: number;
  player_preferences?: { assistance_sequence?: number; preferences?: JoystickPreferences & {
    invert_mouse?: boolean; mouse_sensitivity?: number; show_help?: boolean;
    keys?: string[]; sound_volume?: number; music_volume?: number; sound_enabled?: boolean; music_enabled?: boolean; speech_enabled?: boolean } };
  frontend_media?: { campaign_return?: { phase: string; cutscene_id?: number } };
  campaign_menu?: { phase: string; selected_level_id?: string; briefing_speech?: SpeechSegment };
  display_settings?: { reflections: boolean; top_bar?: boolean; minimap?: boolean; flat_shading?: boolean; sky?: boolean; shadows?: boolean; resolution_mode?: number; viewport_size?: number };
  source_player_names_visible?: boolean;
};
const encoder = new TextEncoder();
const json = (body: unknown, status = 200): LocalReply => ({ status, body: JSON.stringify(body), headers: { 'Content-Type': 'application/json' } });

class TerrainPublication {
  revision = 0;
  private mutation?: bigint;
  private handle?: bigint;
  private session = 0n;
  bytes: Uint8Array<ArrayBuffer> = new Uint8Array(0);

  refresh(core: OriginalWasi, handle: bigint, generation: bigint, mutation: bigint): void {
    // Rust tracks the canonical terrain across all five planes, including
    // spell impacts and castle construction. A load can reuse a generation.
    if (this.handle === handle && generation === this.session && mutation === this.mutation) return;
    const planeSize = 65_536, length = 5 * planeSize;
    const scratch = core.scratch(length + 8);
    for (let kind = 0; kind < 5; kind++) {
      core.call('mc_native_campaign_terrain_plane_copy_u8', handle, generation, kind,
        scratch + 8 + kind * planeSize, planeSize, scratch);
      if (core.view().getUint32(scratch, true) !== planeSize) throw new Error('Incomplete WASM terrain plane');
    }
    this.bytes = core.bytes(scratch + 8, length).slice();
    this.handle = handle;
    this.session = generation;
    this.mutation = mutation;
    this.revision++;
  }
}

export class OriginalLocalRuntime {
  private identity!: Identity;
  private handle: bigint;
  private readonly input = new LocalFlightInput();
  private running = false;
  private deadline = 0;
  private clockRemainder = 0;
  private sequence = 0;
  private nextRequest = 0;
  private lastRequest?: { body: string; reply: LocalReply };
  private packet: ArrayBuffer | null = null;
  private wakeFrame?: () => void;

  // One outstanding frame request provides backpressure. Let the worker
  // process input and menu commands while the renderer waits for a new tick.
  waitForFrame(wake: () => void): boolean {
    if (!this.running || this.wakeFrame) return false;
    this.wakeFrame = wake;
    return true;
  }

  private publishPacket(packet: ArrayBuffer | null): void {
    if (!packet) this.waterContacts.clear();
    this.packet = packet;
    const wake = this.wakeFrame;
    this.wakeFrame = undefined;
    wake?.();
  }

  submitControl(control: Command): void {
    // Fast controls still pass through the same validation as ordered RPCs.
    // A late renderer callback must not mutate a subsequent menu session.
    if (!this.running && control.action !== 'reset_input') return;
    try {
      if (control.action === 'reset_input' || control.action === 'menu' || control.action === 'tmap_draw') {
        this.control(control);
      }
    } catch (error) {
      this.stopOnError(error);
    }
  }

  submitInput(command: Command, sequence: number): void {
    if (this.running) this.input.submit(command, sequence, performance.now());
  }
  private lastMenu: MenuAdmission | null = null;
  private menuState = 0;
  private currentLife = 0;
  private failure: string | null = null;
  private readonly terrain = new TerrainPublication();

  private frontend?: LocalFrontend;
  private revision = 0;
  private active = 0;
  private audio: LocalAudio;
  private readonly speech: LocalSpeech;
  constructor(private readonly core: OriginalWasi, private readonly inputs: MissionInputs,
    private readonly textureSizes: Map<number, number>, private readonly discSpeech = false) {
    this.audio = new LocalAudio(core, inputs.layouts);
    this.speech = new LocalSpeech(core);
    const scratch = core.scratch(8);
    core.call('mc_game_runtime_create_v1', scratch);
    this.handle = core.view().getBigUint64(scratch, true);
    this.refreshIdentity();
    core.send('mc_game_runtime_bootstrap_package_set_json_v1', [this.handle, this.outer], {
      request_contract: 'carpet-flight-installed-package-set-bootstrap/v1', packages: inputs.packages, defer_environment: !!inputs.levels,
    });
    this.refreshIdentity();
    if (inputs.levels) {
      core.call('mc_game_runtime_cancel_loading_v1', this.handle, this.outer);
      this.refreshIdentity();
      // F4 and the other native audio preferences write to the in-memory WASI profile.
      core.send('mc_game_runtime_preferences_command_json_v1', [this.handle, this.outer],
        { operation: 'install', profile_dir: '/profile' });
      this.refreshIdentity();
      if (core.has('mc_browser_frontend_open')) this.frontend = new LocalFrontend(core, inputs);
      if (inputs.media) {
        this.media({ operation: 'install', catalog: inputs.media, startup: false, audio_available: true });
        this.mediaFrame();
      }
    } else this.openLevel();
    setInterval(() => this.pump(), 5);
  }

  // A paused slot may belong to a different environment. The desktop
  // presenter reads its saved definition and retains the candidate while
  // the worker mounts that island before the next frontend frame.
  pendingRestore = 0;

  async prepare(path: string, body: string, load: (index: number) => Promise<[ArrayBuffer, Map<number, number>, number?, ArrayBuffer?]>) {
    const value = JSON.parse(body);
    if (!this.inputs.levels) return;
    const restore = path === '/frontend' && this.pendingRestore;
    if (!restore && (value.sequence !== this.nextRequest || value.action !== 'start_mission')) return;
    const index = restore || this.inputs.levels.indexOf(this.identity.campaign_menu?.selected_level_id ?? '') + 1;
    if (!index || !this.inputs.levels[index - 1]) throw new Error('Choose an available mission on the map.');
    const [files, textures, shared, changes] = await load(index);
    this.core.mountEnvironment(index, files, shared ?? index, changes);
    this.textureSizes.clear();
    for (const [key, size] of textures) this.textureSizes.set(key, size);
    this.active = index;
    this.pendingRestore = 0;
  }

  private media(command: Command) {
    this.core.send('mc_game_runtime_media_command_json_v1', [this.handle, this.outer], command);
    this.refreshIdentity();
  }

  private mediaFrame(escape = false) {
    this.media({ operation: 'frame', elapsed_us: 100000, input: false, escape });
  }

  private openLevel() {
    const core = this.core;
    core.call('mc_game_runtime_open_level_v1', this.handle, this.outer);
    this.refreshIdentity();
    this.bindSession();
  }

  private bindSession() {
    const core = this.core;
    const paused = this.paused;
    if (!paused) core.call('mc_game_runtime_pause_v1', this.handle, this.outer);
    this.refreshIdentity();
    core.send('mc_game_runtime_preferences_command_json_v1', [this.handle, this.outer], {
      operation: 'install_languages', cache_dir: '/language',
    });
    this.refreshIdentity();
    if (!paused) core.call('mc_game_runtime_resume_v1', this.handle, this.outer);
    this.refreshIdentity();
    this.revision++;
    this.speech.reset();
    this.clockRemainder = 0; this.lastMenu = null;
    this.input.reset(true);
    if (this.active) this.audio.bind('env' + this.active);
    this.publish();
  }

  private refreshIdentity(): void {
    this.identity = this.core.json('mc_game_runtime_identity_json_v1', [this.handle], 65_536);
  }
  private get outer(): bigint { return BigInt(this.identity.generation); }
  private get generation(): bigint { return BigInt(this.identity.session!.generation); }
  private get tick(): bigint { return BigInt(this.identity.session!.tick); }
  private get paused(): boolean { return this.identity.mode === 'paused'; }
  private get speechAvailable(): boolean {
    // Bonus missions can reuse earlier tracks. The mission number is not a CD index.
    return !!this.inputs.levels && this.speech.available && (this.discSpeech || this.active <= 5);
  }
  private get native(): [bigint, bigint, bigint] { return [this.handle, this.generation, this.tick]; }
  private get guarded(): [bigint, bigint, bigint, bigint] { return [this.handle, this.outer, this.generation, this.tick]; }

  private status() {
    return { native_frontend: !!this.frontend, tmap_receipt_sequence: true, ready: this.failure === null, error: this.failure, running: this.running, paused: this.paused,
      next_sequence: this.nextRequest, asset_revision: this.revision, level_id: this.identity.active_runtime_flow?.bound_level_id,
      phase: this.identity.campaign_menu?.phase ?? this.identity.mode, campaign_menu: this.identity.campaign_menu,
      ...(this.inputs.levels ? { mission_number: this.active, settings: this.identity.player_preferences?.preferences,
        return_clip: this.identity.frontend_media?.campaign_return?.cutscene_id, can_play_intro: true, visual_pack: false } : {}),
      renderer: 'geometry', preference_keys: this.identity.player_preferences?.preferences?.keys ?? [],
      speech_available: this.speechAvailable, speech_enabled: this.identity.player_preferences?.preferences?.speech_enabled,
      has_save: false };
  }

  private snapshot(name: string, args: (number | bigint)[], layout: Layout) {
    const offset = this.core.scratch(layout.size);
    this.core.call(name, ...args, offset, layout.size);
    return this.checkedLayout(offset, layout);
  }
  private checkedLayout(offset: number, layout: Layout) {
    const row = parseLayout(this.core.view(), offset, layout);
    if (row.abi_version !== 2 || row.struct_size !== layout.size || row.generation !== this.generation.toString() ||
        (row.tick !== undefined && row.tick !== this.tick.toString())) throw new Error('Stale WASM presentation record');
    return row;
  }
  private mapRows(offset: number, count: number, layout: Layout) {
    return Array.from({ length: count }, (_, index) => this.checkedLayout(offset + index * layout.size, layout));
  }
  // The two map endpoints return the same revisioned envelope. The HUD
  // consumes its ordered label rows and checks them against the player dots.
  private mapLabels(visibility: number, fullMap: boolean) {
    if (!(visibility & 8)) return [];
    const endpoint = fullMap ? 'mc_native_campaign_world_map_labels_json' : 'mc_native_campaign_minimap_labels_json';
    const data = this.core.json<{schema: string; generation: number; tick: number; labels: unknown[]}>(endpoint, this.native, 8192);
    if (data.schema !== 'mc2-campaign-minimap-labels/v1' || String(data.generation) !== String(this.generation) ||
        String(data.tick) !== String(this.tick) || !Array.isArray(data.labels) || data.labels.length > 8)
      throw new Error('Invalid WASM map labels');
    return data.labels;
  }
  private minimap() {
    const { MinimapState, MinimapEntity, MinimapMark } = this.inputs.layouts;
    const state = this.snapshot('mc_native_campaign_minimap_state', this.native, MinimapState);
    const rows = (name: string, count: number, layout: Layout) => {
      if (!Number.isInteger(count) || count < 0 || count > 4096) throw new Error('Invalid WASM minimap row count');
      if (!count) return [];
      const scratch = this.core.scratch(count * layout.size + 8);
      this.core.call(name, ...this.native, 0, scratch + 8, count, layout.size, scratch);
      if (this.core.view().getUint32(scratch, true) !== count) throw new Error('Incomplete WASM minimap');
      return this.mapRows(scratch + 8, count, layout);
    };
    const entities = rows('mc_native_campaign_minimap_entities_copy', state.entity_count, MinimapEntity);
    const marks = rows('mc_native_campaign_minimap_marks_copy', state.mark_count, MinimapMark);
    const coverage = this.core.read('mc_native_campaign_minimap_terrain_coverage_copy', this.native, 4096);
    if (coverage.length !== 4096) throw new Error('Incomplete WASM minimap coverage');
    const labels = this.mapLabels(state.visibility_flags, false);
    return { entities, marks, coverage: Array.from(coverage), visibility_flags: state.visibility_flags, labels };
  }
  private worldMap() {
    const { MinimapState, MinimapEntity, MinimapMark } = this.inputs.layouts;
    const entityLimit = 1000, markLimit = 64;
    const sceneBytes = 64_000, paletteBytes = 768;
    const base = this.core.scratch(sceneBytes + paletteBytes + entityLimit * MinimapEntity.size + markLimit * MinimapMark.size + MinimapState.size);
    const palette = base + sceneBytes;
    const entities = palette + paletteBytes;
    const marks = entities + entityLimit * MinimapEntity.size;
    const state = marks + markLimit * MinimapMark.size;
    this.core.call('mc_native_campaign_world_map_copy', ...this.native, base, sceneBytes, palette, paletteBytes,
      entities, entityLimit, marks, markLimit, state, MinimapState.size);
    const row = this.checkedLayout(state, MinimapState);
    if (row.entity_count > entityLimit || row.mark_count > markLimit) throw new Error('Invalid WASM world map extents');
    const result = { entities: this.mapRows(entities, row.entity_count, MinimapEntity),
      marks: this.mapRows(marks, row.mark_count, MinimapMark), visibility_flags: row.visibility_flags };
    const labels = this.mapLabels(row.visibility_flags, true);
    return { ...result, labels };
  }

  private tmapPixels() {
    const bytes = this.core.read('mc_game_runtime_tmap_pixels_copy_v1', this.guarded, 2 * 1024 * 1024);
    const view = new DataView(bytes.buffer);
    const count = view.getUint16(0, true);
    if (count > 504) throw new Error('Invalid WASM TMAP count');
    let at = 2, lastSelector = -1;
    const images: { selector: number; pixels: string }[] = [];
    for (let i = 0; i < count; i++) {
      const selector = view.getUint16(at, true), length = view.getUint32(at + 2, true);
      at += 6;
      if (selector <= lastSelector || selector >= 504 || !length || at + length > bytes.length)
        throw new Error('Invalid WASM TMAP extent');
      const expected = this.textureSizes.get(selector);
      if (expected !== undefined) {
        if (length !== expected) throw new Error('WASM TMAP does not match the atlas');
        const pixels = bytes.subarray(at, at + length);
        const text: string[] = [];
        for (let j = 0; j < pixels.length; j += 8192) text.push(String.fromCharCode(...pixels.subarray(j, j + 8192)));
        images.push({ selector, pixels: btoa(text.join('')) });
      }
      at += length;
      lastSelector = selector;
    }
    if (at !== bytes.length) throw new Error('Trailing WASM TMAP data');
    return images;
  }

  private wizardEntities(): { source_slot: number; entity: number; is_ai: boolean; life: number; max_life: number }[] {
    if (!this.core.has('mc_native_campaign_world_sorcerer_labels_copy')) return [];
    const scratch = this.core.scratch(16 * 80 + 8);
    this.core.call('mc_native_campaign_world_sorcerer_labels_copy', ...this.native, scratch + 8, 16, 80, scratch);
    const view = this.core.view();
    const count = view.getUint32(scratch, true);
    if (count > 16) throw new Error('Invalid WASM sorcerer label count');
    const rows: { source_slot: number; entity: number; is_ai: boolean; life: number; max_life: number }[] = [];
    for (let i = 0; i < count; i++) {
      const base = scratch + 8 + i * 80;
      if (view.getUint32(base, true) !== 2 || view.getUint32(base + 4, true) !== 80)
        throw new Error('Invalid WASM sorcerer label row');
      const entity = view.getUint16(base + 24, true);
      if (!entity) continue;
      const slot = view.getUint8(base + 26);
      rows.push({
        source_slot: slot,
        entity,
        is_ai: slot !== 0,
        life: view.getInt32(base + 32, true),
        max_life: view.getInt32(base + 36, true),
      });
    }
    return rows;
  }

  // Water ends a Meteor without a lasting damage controller. The local
  // worker publishes every tick, but the next draw can skip the whole
  // flight. Preserve just the confirmed water contacts for four ticks.
  private readonly waterContacts = new Map<number, { tick: bigint; sample: number[] }>();
  private contactSession?: string;
  private contactGeneration?: bigint;

  private recentMeteorHits(rows: number[]): number[] | undefined {
    const session = this.identity.session!.session_id;
    const tick = this.tick;
    if (session !== this.contactSession || this.generation !== this.contactGeneration) {
      this.waterContacts.clear();
      this.contactSession = session;
      this.contactGeneration = this.generation;
    }
    for (let i = 0; i < rows.length; i += 8) {
      if (rows[i + 2] !== 9 || rows[i + 3] !== 2) continue;
      // The upper byte is the land pulse width. The zero-width water
      // sample is emitted only for the flyer's own matching splash.
      const strength = rows[i + 7]!;
      if (strength < 1 || strength > 3) continue;
      this.waterContacts.set(rows[i]!, { tick, sample: [rows[i]!, rows[i + 1]!, rows[i + 4]!, rows[i + 5]!, strength] });
    }
    let recent: number[] | undefined;
    for (const [id, hit] of this.waterContacts) {
      const age = tick - hit.tick;
      if (age < 0n || age > 4n) this.waterContacts.delete(id);
      else if (age > 0n) (recent ??= []).push(Number(age), ...hit.sample);
    }
    return recent;
  }

  private spellVisuals(): number[] {
    const name='mc_native_campaign_spell_visuals_copy_v1', core=this.core;
    if (!core.has(name)) return [];
    const scratch=core.scratch(8+4096*16);
    core.call(name,...this.native,scratch+8,4096,16,scratch);
    const count=core.view().getUint32(scratch,true);
    if (count>4096) throw Error('Invalid spell visual count');
    return Array.from(new Uint16Array(core.view().buffer,scratch+8,count*8));
  }

  private publish(): void {
    if (!this.identity.session) { this.publishPacket(null); return; }
    const core = this.core;
    core.call('mc_game_runtime_presentation_frame_v1', ...this.guarded, 1);
    const observation = core.read('mc_game_runtime_render_observation_copy_v1', this.guarded, 2 * 1024 * 1024);
    const { value: observed, terrain_mutation_sequence } = decodeRenderPublication(observation);
    const camera = observed.source_camera_pose;
    const palette = core.read('mc_native_campaign_palette_copy', this.native, 768);
    if (palette.length !== 768) throw new Error('Invalid WASM palette');
    this.terrain.refresh(core, this.handle, this.generation, terrain_mutation_sequence);
    const scratch = core.scratch(4096 * 64 + 8);
    core.call('mc_native_campaign_world_entity_presentations_copy', ...this.native, camera.yaw, scratch + 8, 4096, 64, scratch);
    const rowCount = core.view().getUint32(scratch, true);
    if (rowCount > 4096) throw new Error('Invalid WASM world row count');
    const frame = new Uint8Array(832 + rowCount * 64);
    const view = new DataView(frame.buffer);
    frame.set(encoder.encode('MCW1'));
    view.setUint16(4, 1, true); view.setUint16(6, 64, true);
    view.setBigUint64(8, this.outer, true); view.setBigUint64(16, this.generation, true);
    view.setBigUint64(24, this.tick, true); view.setBigUint64(32, BigInt(++this.sequence), true);
    view.setBigUint64(40, BigInt(this.terrain.revision), true);
    view.setUint32(48, rowCount, true); view.setUint32(52, 64, true);
    frame.set(palette, 64);
    frame.set(core.bytes(scratch + 8, rowCount * 64), 832);
    const hud = this.snapshot('mc_native_campaign_day_hud_state', this.native, this.inputs.layouts.Hud);
    const objective = this.snapshot('mc_native_campaign_objective_stage_state', [this.handle, this.generation, 0, 0], this.inputs.layouts.Objective);
    const menuOffset = core.scratch(8);
    core.call('mc_game_runtime_player_menu_state_v1', ...this.guarded, menuOffset);
    const menuState = this.menuState = core.view().getUint8(menuOffset);
    const menu = observed.source_menu_admission;
    if (menu && Boolean(this.lastMenu?.map_open) !== menu.map_open) this.input.mapChanged();
    if (menu) this.lastMenu = { action: menu.action, admitted: menu.admitted, map_open: menu.map_open,
      spells_open: menu.spells_open, player_information_open: menu.player_information_open };
    this.currentLife = observed.player_vitals.life;
    const preferences = this.identity.player_preferences?.preferences;
    const wizards = this.wizardEntities();
    const spells = this.spellVisuals();
    const state = encoder.encode(JSON.stringify({ spell_visuals: spells, recent_meteor_hits: this.recentMeteorHits(spells),
      spell_viewer: wizards.find(w => w.source_slot === 0)?.entity, sequence: this.sequence, runtime_generation: this.outer.toString(),
      session_generation: this.generation.toString(), tick: this.tick.toString(), asset_revision: this.revision,
      input_ack: this.input.applied, flight_assistance_sequence: this.identity.player_preferences?.assistance_sequence ?? 0,
      invert_mouse: preferences?.invert_mouse === true, mouse_sensitivity: preferences?.mouse_sensitivity ?? 100,
      show_help: preferences?.show_help === true, source_speed_index: this.identity.source_speed_index ?? 0,
      paused: this.paused, player_pose: observed.player_pose, source_menu_admission: this.lastMenu, source_menu_state: menuState,
      sound_enabled: preferences?.sound_enabled !== false, sound_volume: preferences?.sound_volume ?? 127,
      music_enabled: preferences?.music_enabled !== false, music_volume: preferences?.music_volume ?? 127,
      campaign_music: this.audio.music(this.native),
      gameplay_audio: this.audio.events(this.native, observed.effect_head, this.running, preferences?.sound_volume ?? 127),
      hud, minimap: this.minimap(), objective, tmap_pixels: this.tmapPixels(),
      ...(this.lastMenu?.map_open ? { world_map: this.worldMap() } : {}),
      preference_keys: preferences?.keys ?? [], map_key: preferences?.keys?.[4] ?? null,
      reflections: this.identity.display_settings?.reflections === true,
      top_bar_visible: this.identity.display_settings?.top_bar !== false,
      minimap_visible: this.identity.display_settings?.minimap !== false,
      flat_shading: this.identity.display_settings?.flat_shading === true,
      sky: this.identity.display_settings?.sky !== false,
      shadows: this.identity.display_settings?.shadows !== false,
      resolution_mode: this.identity.display_settings?.resolution_mode ?? 0,
      viewport_size: this.identity.display_settings?.viewport_size ?? 40,
      source_player_names_visible: this.identity.source_player_names_visible !== false,
      ...(this.identity.source_player_names_visible !== false ? { wizard_entities: wizards } : {}),
      speech_available: this.speechAvailable, speech_enabled: preferences?.speech_enabled,
      objective_speech: this.speechAvailable ? this.speech.events(this.handle, this.generation, observed.effect_head) : [],
    }));
    const packet = new Uint8Array(16 + frame.length + state.length + observation.length);
    const header = new DataView(packet.buffer);
    packet.set(encoder.encode('MCB1'));
    header.setUint32(4, frame.length, true); header.setUint32(8, state.length, true); header.setUint32(12, observation.length, true);
    packet.set(frame, 16); packet.set(state, 16 + frame.length); packet.set(observation, 16 + frame.length + state.length);
    this.publishPacket(packet.buffer);
  }

  private timescale = 1;

  private pump(): void {
    if (!this.running || performance.now() < this.deadline) return;
    try {
      const command = this.input.turn(performance.now());
      if (command.full_stop) Object.assign(command, { cast_selected: false, recover_player: false, remove_castle_stage: false });
      else if (command.cast_selected || command.recover_player) {
        if (this.currentLife < 0) Object.assign(command, { cast_selected: false, recover_player: true });
        else if (command.recover_player) command.recover_player = false;
      }
      this.clockRemainder += 100;
      command.elapsed_centiseconds = Math.floor(this.clockRemainder / 30);
      this.clockRemainder %= 30;
      const assistance = this.identity.player_preferences?.assistance_sequence;
      this.core.send('mc_game_session_step_json_v1', this.native, command);
      this.refreshIdentity();
      // Recenter before another turn, even if rendering is several turns behind.
      if (assistance !== this.identity.player_preferences?.assistance_sequence) this.input.recenter();
      this.audio.music(this.native, true);

      this.deadline = Math.max(this.deadline + 1000 / (30 * this.timescale), performance.now());
      const changed = this.core.scratch(8);
      this.core.call('mc_game_runtime_finish_mission_if_ready_result_v1', ...this.guarded, changed);
      if (this.core.view().getUint8(changed)) { this.running = false; this.refreshIdentity(); }
      this.publish();
    } catch (error) {
      this.stopOnError(error);
    }
  }

  private stopOnError(error: unknown): void {
    this.failure = error instanceof Error ? error.message : String(error);
    this.running = false;
    this.publishPacket(null);
  }

  private control(value: Command): void {
    switch (value.action) {
      case 'open_campaign':
        if (this.inputs.media) this.mediaFrame();
        this.core.call('mc_game_runtime_restart_new_game_v1', this.handle, this.outer);
        this.refreshIdentity();
        this.core.call('mc_game_runtime_show_new_game_map_v1', this.handle, this.outer);
        break;
      case 'speech_complete':
        this.speech.complete(String(value.generation), String(value.event_sequence));
        return;
      case 'audio_complete':
        if (!this.identity.session || String(value.generation) !== this.generation.toString()) return;
        this.audio.complete(this.handle, BigInt(String(value.generation)), Number(value.voice), BigInt(String(value.event_sequence)));
        return;
      case 'toggle_help': case 'toggle_flight_assistance': case 'toggle_sound': case 'toggle_music': case 'toggle_speech':
      case 'toggle_reflections': case 'toggle_sky': case 'toggle_shadows': case 'toggle_dynamic_lighting':
      case 'source_brightness': {
        const session = this.identity.session;
        if (!session) return;
        const action = value.action.slice(7);
        const command = action === 'help' ? { operation: 'source_help_mode' }
          : action === 'flight_assistance' ? { operation: 'source_flight_assistance' }
          : value.action === 'source_brightness' ? { operation: 'source_brightness', action: 'cycle' }
          : action === 'speech' ? { operation: 'source_audio', action, speech_available: this.speechAvailable }
          : { operation: action === 'music' || action === 'sound' ? 'source_audio' : 'source_graphics', action };
        this.core.send('mc_game_runtime_preferences_command_json_v1', [this.handle, this.outer], {
          ...command, session_guard: { session_id: session.session_id, generation: session.generation, expected_tick: session.tick },
        });
        break;
      }
      case 'source_speed': {
        if (!this.running || this.paused) return;
        const code = this.core.status('mc_game_runtime_source_speed_v1', [...this.guarded, 0]);
        if (code !== 0 && code !== 16) throw new Error('Could not change game speed');
        break;
      }
      case 'save_settings': {
        const patch = value.preferences as Command;
        const update = Object.keys(patch).length === 1 && typeof patch.invert_mouse === 'boolean'
          ? { operation: 'set_mouse_inversion', inverted: patch.invert_mouse }
          : { operation: 'apply', preferences: { ...this.identity.player_preferences?.preferences, ...patch } };
        this.core.send('mc_game_runtime_preferences_command_json_v1', [this.handle, this.outer], update);
        break;
      }
      case 'finish_return': case 'return_title': case 'dismiss_results': case 'select_mission': case 'start_mission':
        this.running = false;
        // The pre-rendered clip has ended or the player skipped it. Drain the
        // native clip and input-release phases before admitting menu input.
        if (this.identity.frontend_media?.campaign_return) {
          if (this.inputs.media) this.mediaFrame(true);
          else this.media({ operation: 'failed', message: 'No return media in this installation.' });
          for (let i = 0; this.identity.frontend_media?.campaign_return && i < 32; i++) this.mediaFrame();
        }
        if (value.action === 'finish_return') break;
        if (value.action === 'return_title' && this.identity.session)
          this.core.call('mc_game_runtime_close_v1', ...this.guarded);
        else if (this.identity.mode !== 'loading')
          this.core.send('mc_game_runtime_campaign_menu_command_json_v1', [this.handle, this.outer],
            { action: value.action, level_id: value.level_id });
        if (value.action === 'start_mission') { this.refreshIdentity(); this.openLevel(); return; }
        break;
      case 'start': case 'resume':
        if (this.paused) this.core.call('mc_game_runtime_resume_v1', this.handle, this.outer);
        this.running = true;
        this.deadline = performance.now();
        break;
      case 'pause':
        if (!this.paused) this.core.call('mc_game_runtime_pause_v1', this.handle, this.outer);
        this.running = false;
        this.input.reset(true);
        break;
      case 'reset_input': this.input.reset(); return;
      case 'reset':
        if (this.paused) {
          this.core.call('mc_game_runtime_resume_v1', this.handle, this.outer);
          this.refreshIdentity();
        }
        this.core.call('mc_game_session_reset_v1', ...this.native);
        this.refreshIdentity();
        this.core.call('mc_game_runtime_pause_v1', this.handle, this.outer);
        this.running = false;
        this.input.reset(true); this.clockRemainder = 0; this.lastMenu = null;
        break;
      case 'map': this.queueTurn({ abandon_action: 'toggle_gameplay_map' }); return;
      case 'menu': this.queueTurn({ abandon_action: value.menu_action }); return;
      case 'select_spell': this.queueTurn({ select_spell: value.spell_id }); return;
      case 'assign_spell': this.queueTurn({ assign_spell: { spell_id: value.spell_id, tier: value.tier, hand: value.hand } }); return;
      case 'mark_spell': this.queueTurn({ mark_spell: { spell_id: value.spell_id, hand: value.hand, holder_actor: value.holder_actor } }); return;
      case 'cycle_marked_spell': this.queueTurn({ cycle_marked_spell: { hand: value.hand, direction: value.direction } }); return;
      case 'toggle_player_names': this.core.call('mc_game_runtime_toggle_player_names_v1', ...this.guarded); break;
      case 'toggle_icons_map': this.core.call('mc_game_runtime_toggle_icons_map_v1', ...this.guarded); break;
      case 'toggle_panel_transparency': this.core.call('mc_game_runtime_toggle_panel_transparency_v1', ...this.guarded); break;
      case 'toggle_flat_shading': this.core.call('mc_game_runtime_toggle_flat_shading_v1', ...this.guarded); break;
      case 'source_viewport': {
        if (value.direction !== 'enlarge' && value.direction !== 'shrink') throw new Error('Invalid source viewport direction');
        this.core.call('mc_game_runtime_source_viewport_v1', ...this.guarded, value.direction === 'enlarge' ? 2 : 3);
        break;
      }
      case 'tmap_draw': {
        if (value.draw_sequence !== undefined && value.draw_sequence !== String(this.sequence)) return;
        if (!this.identity.session || value.runtime_generation !== this.outer.toString() ||
            value.session_generation !== this.generation.toString() || value.tick !== this.tick.toString()) return;
        const selectors = value.selectors;
        if (!Array.isArray(selectors) || selectors.length > 504 || !selectors.every((n, i) =>
          Number.isInteger(n) && n >= 0 && n < 504 && (i === 0 || n > selectors[i - 1]))) throw new Error('Invalid WASM draw selectors');
        const scratch = this.core.scratch(Math.max(8, selectors.length * 2));
        selectors.forEach((n, i) => this.core.view().setUint16(scratch + i * 2, n, true));
        this.core.call('mc_game_runtime_tmap_draw_v1', ...this.guarded, Number(value.yaw), scratch, selectors.length);
        return;
      }
      default: throw new Error('Unsupported campaign command: ' + String(value.action));
    }
    this.refreshIdentity();
    this.publish();
  }
  private queueTurn(fields: Command): void {
    if (!this.running || this.paused) throw new Error('The mission is not accepting turn controls');
    this.input.queue(fields);
  }

  private menuFrame(request: string): LocalReply {
    if (!this.frontend) throw new Error('Missing WASM frontend');
    const { elapsed, events } = JSON.parse(request);
    if (!Number.isInteger(elapsed) || elapsed < 0 || elapsed > 250000 || !Array.isArray(events))
      throw new Error('Invalid menu input');
    const previous = this.handle;
    const wasPaused = this.paused;
    const frame = this.frontend.frame(this.handle, events, elapsed);
    this.handle = frame.handle;
    this.refreshIdentity();
    if (frame.command >= 8) {
      this.pendingRestore = frame.command - 7;
    } else if (frame.command === 2 || frame.command === 3) {
      this.input.queue({abandon_action: frame.command === 2 ? 'confirm_abandon' : 'cancel_abandon_confirmation'});
      this.deadline = performance.now();
      this.pump();
    } else if (!this.identity.session) {
      this.running = false;
      this.input.reset(true);
      this.menuState = 0;
      this.publishPacket(null);
    } else if (this.handle !== previous) {
      this.running = false;
      this.bindSession();
    } else if (wasPaused && !this.paused) {
      this.running = true;
      this.deadline = performance.now();
      this.publish();
    }
    const {phase, level_id, settings, asset_revision, paused} = this.status();
    const cue = this.identity.campaign_menu?.briefing_speech;
    const briefing = phase === 'mission_select' && settings?.sound_enabled !== false &&
      settings?.speech_enabled !== false && cue && (this.discSpeech || cue.track <= 5) ? cue : undefined;
    const joystick = { setup: frame.setup, input_device: settings?.input_device,
      joystick_dead_zone: settings?.joystick_dead_zone, joystick_response: settings?.joystick_response,
      joystick_calibration: settings?.joystick_calibration };
    return frontendReply(frame.body, { joystick, briefing, soundVolume: settings?.sound_volume, phase, level_id, paused, asset_revision, running: this.running,
      abandon_open: this.menuState === 13 || this.menuState === 14,
      command: frame.command, music: settings?.music_enabled, volume: settings?.music_volume });
  }

  request(path: string, body?: string): LocalReply {
    if (path === '/frontend' && body) return this.menuFrame(body);
    if (path === '/status') return json(this.status());
    if (this.failure) return json({ error: this.failure }, 500);
    const [endpoint, query] = path.split('?', 2);
    const params = new URLSearchParams(query);
    if (endpoint === '/assets/gameplay-sound') {
      const wave = this.audio.sample(Number(params.get('id')));
      return wave && Number(params.get('revision')) === this.revision
        ? { body: wave, headers: { 'Content-Type': 'audio/wav' } } : { status: 404 };
    }
    if (endpoint === '/world-packet') {
      if (!this.packet) return { status: 204 };
      if (params.get('after') === String(this.sequence) && params.get('generation') === this.outer.toString())
        return { status: 204, headers: { 'X-Scene-Pending': '1' } };
      return { body: this.packet.slice(0) };
    }
    if (endpoint === '/terrain') return { body: this.terrain.bytes.slice().buffer };
    if (!body) return json({ error: 'Invalid local game request' }, 400);
    if (body === this.lastRequest?.body) return this.lastRequest.reply;
    const value = JSON.parse(body) as Command;
    if (value.sequence !== this.nextRequest) return json({ error: 'Local game command out of sequence' }, 409);
    let consoleReply: unknown;
    if (endpoint === '/input') {
      this.submitInput(value.command as Command, this.nextRequest);
    } else if (endpoint === '/control' && value.action === 'debug_command') {
      consoleReply = this.core.exchange('mc_game_session_debug_command_json_v1', [this.handle, this.outer], value.request, 4096);
      this.refreshIdentity();
      const request = value.request as Command;
      if (request.operation === 'execute' && typeof request.line === 'string' && /^(win|complete)$/i.test(request.line.trim())) {
        if (this.paused) this.core.call('mc_game_runtime_resume_v1', this.handle, this.outer);
        this.refreshIdentity();
        const changed = this.core.scratch(8);
        this.core.call('mc_game_runtime_finish_mission_if_ready_result_v1', ...this.guarded, changed);
        if (this.core.view().getUint8(changed)) { this.running = false; this.refreshIdentity(); }
      }
      this.publish();
    } else if (endpoint === '/control' && value.action === 'timescale') {
      const scale = Number(value.scale);
      if (!(scale >= .1 && scale <= 8)) return json({error: 'Timescale must be 0.1 through 8'}, 400);
      this.timescale = scale;
    } else if (endpoint === '/control') this.control(value);
    else return json({ error: 'Unknown local game request' }, 404);
    this.nextRequest++;
    const reply = endpoint === '/input' || value.action === 'tmap_draw' || value.action === 'reset_input'
      ? json({ next_sequence: this.nextRequest }) : json({...this.status(), console: consoleReply});
    this.lastRequest = { body, reply };
    return reply;
  }
}
