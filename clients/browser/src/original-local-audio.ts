import { OriginalWasi, parseLayout, type MissionInputs } from './original-wasi';
import type { GameplayVoice } from './original-audio';

/** Mirror the native bridge's presentation clock. Rust selects the score and owns the voice pool. */
export class LocalAudio {
  private remainder = 0;
  private timer = '';
  private cursor?: bigint;
  private pending = new Set<bigint>();
  private voices: GameplayVoice[] = [];
  private generation = 0n;
  private readonly samples = new Map<number, Uint8Array<ArrayBuffer>>();

  constructor(private core: OriginalWasi, private layouts: MissionInputs['layouts']) {}

  bind(directory: string) {
    this.samples.clear();
    const bank = this.core.file(directory + '/audio/selected.bank');
    const descriptor = JSON.parse(new TextDecoder().decode(this.core.file(directory + '/audio/descriptor.json')));
    const view = new DataView(bank.buffer, bank.byteOffset, bank.byteLength);
    const rows = descriptor.sound.records;
    const base = 32 + rows.length * 32;
    for (const row of rows) {
      if (!row.wav || !row.asset_path || row.filename.toUpperCase() === 'NULL.WAV') continue;
      const entry = row.sound_id * 32;
      const offset = base + view.getUint32(entry + 18, true);
      this.samples.set(row.sound_id, bank.subarray(offset, offset + view.getUint32(entry + 26, true)));
    }
  }
  sample(id: number) { return this.samples.get(id)?.slice().buffer; }

  music(args: [bigint, bigint, bigint], advance = false) {
    const layout = this.layouts.MusicSnapshot;
    if (!layout) return;
    const ptr = this.core.scratch(layout.size);
    this.core.call('mc_native_campaign_day_music_state', ...args, ptr, layout.size);
    const row = parseLayout(this.core.view(), ptr, layout);
    if (advance) {
      const timer = [row.generation, row.start_count, row.target_mode].join('/');
      if (!row.timer_active || this.timer !== timer) this.remainder = 0;
      this.timer = timer;
      if (row.timer_active) {
        this.remainder += row.timer_hz;
        const callbacks = Math.floor(this.remainder / 30);
        this.remainder %= 30;
        if (callbacks) this.core.call('mc_native_campaign_day_music_advance', ...args, callbacks, ptr, layout.size);
      }
    }
    return { ...row, playing: !!row.playing, timer_active: !!row.timer_active };
  }

  complete(handle: bigint, generation: bigint, voice: number, sequence: bigint) {
    if (this.generation !== generation) return;
    const code = this.core.status('mc_game_runtime_audio_voice_complete_v1', [handle, generation, voice, sequence]);
    if (code && code !== 10) throw new Error('Unable to release a completed voice');
  }

  events(args: [bigint, bigint, bigint], head: bigint, running: boolean, volume: number) {
    const [handle, generation] = args;
    const layout = this.layouts.AudioCommand;
    if (!layout) return [];
    if (this.generation !== generation || !running || this.cursor === undefined) {
      this.generation = generation; this.cursor = head;
      this.pending.clear(); this.voices = [];
      return [];
    }
    while (this.cursor < head) {
      const { value } = this.core.json<{value: { next_cursor: string; events: {event_id: string; sequence: string}[] }}>(
        'mc_game_session_events_json_v1', [...args, this.cursor, 256], 512 * 1024);
      const next = BigInt(value.next_cursor);
      if (next <= this.cursor || next > head) throw new Error('Invalid native sound cursor');
      this.cursor = next;
      for (const row of value.events) {
        if (row.event_id === 'audio.sound_prepared' || row.event_id === 'audio.loop_ended')
          this.pending.add(BigInt(row.sequence));
      }
    }
    for (const sequence of this.pending) {
      const ptr = this.core.scratch(layout.size);
      const code = this.core.status('mc_game_runtime_audio_command_for_event_v1', [handle, generation, sequence, ptr, layout.size]);
      if (code === 10) { this.pending.delete(sequence); continue; }
      if (code) throw new Error('Unable to read a native voice');
      const row = parseLayout(this.core.view(), ptr, layout);
      if (!row.action) continue;
      const playable = [1, 2, 7, 8].includes(row.action) && this.samples.has(row.sound_id);
      if (playable) {
        const targets: Record<number, number> = { 1: 70, 2: 70, 5: 120, 31: 85 };
        this.voices.push({ generation: String(generation), sequence: String(sequence), voice: row.voice_index,
          sound: row.sound_id, rate: row.playback_rate_hz, volume_q15: row.volume_q15, pan_q16: row.pan_q16,
          sound_volume: volume, action: row.action, loop: row.loop_count === -1,
          target: targets[row.sound_id] ?? 127, play_type: row.play_type });
        if (this.voices.length > 128) this.voices.shift();
      }
      this.core.call(playable ? 'mc_game_runtime_audio_command_release_v1' : 'mc_game_runtime_audio_command_discard_v1',
        handle, generation, sequence);
      this.pending.delete(sequence);
    }
    return this.voices;
  }
}
