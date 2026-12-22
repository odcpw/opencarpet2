import damaged from './gog-briefings.json' with { type: 'json' };
import type { SpeechSegment } from './original-speech';

const sector = 2352, rate = 44100, frame = 4;
const path = (file: File) => (file.webkitRelativePath || file.name).toLowerCase();

// Repair the owner's PCM in memory only on an exact 45-sector match.
// Both offline packaging and local playback use this same disc map.
type Repair = { sha256: string; gaps: number[][] };
const repairs: Record<string, Repair> = damaged;

async function identifyTracks(tracks: Blob[]): Promise<Blob[]> {
  return Promise.all(tracks.map(async (pcm, i) => {
    const repair = repairs[i + 1];
    if (!repair) return pcm;
    const intro = await pcm.slice(0, 45 * sector).arrayBuffer();
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', intro));
    const hex = Array.from(hash, byte => byte.toString(16).padStart(2, '0')).join('');
    if (hex !== repair.sha256) return pcm;

    repairLeadIn(new Int16Array(intro), repair.gaps);
    return new Blob([intro, pcm.slice(intro.byteLength)]);
  }));
}

// Half-open stereo frame ranges measured on the damaged disc. Ease the
// edges over 1.45 ms, including the discontinuity at the sector 40 splice.
// Keep the frame count so later cues still line up with the same samples.
function repairLeadIn(samples: Int16Array, gaps: number[][]): void {
  const edge = 64, splice = 40 * sector / frame;
  function soften(start: number, end: number) {
    samples.fill(0, start * 2, end * 2);
    for (let j = 0; j < edge; j++) {
      for (const k of [start - j - 1, end + j]) {
        if (k < 0) continue;
        samples[2 * k] = samples[2 * k]! * j / edge;
        samples[2 * k + 1] = samples[2 * k + 1]! * j / edge;
      }
    }
  }
  for (const gap of gaps) soften(gap[0]!, gap[1]!);
  soften(splice, splice);
}

// Disc audio is stereo PCM16. Blob slices keep the image on disk and never upload it.
export async function ownerSpeech(files: File[], image?: File): Promise<Blob[] | undefined> {
  const cfg = image && files.find(file => path(file) === path(image).replace(/mc2\.dat$/, 'mc2.cfg'));
  if (image && cfg && cfg.size < 65536 && image.size % sector === 0) {
    const starts = Array.from((await cfg.text()).matchAll(/^\s*INDEX\s+01\s+(\d+):(\d+):(\d+)\s*$/gmi),
      ([, m, s, f]) => ((Number(m) * 60 + Number(s)) * 75 + Number(f)) * sector);
    starts.push(image.size);
    if (starts.length === 29 && starts[0] === 0 && starts.every((n, i) => !i || starts[i - 1]! < n))
      return identifyTracks(starts.slice(1, -1).map((start, i) => image.slice(start, starts[i + 2])));
  }

  // The desktop importer can also supply a speech/ directory of uncompressed WAVs.
  const waves = Array.from({length: 27}, (_, i) => {
    const name = 'speech/track' + String(i + 1).padStart(2, '0') + '.wav';
    return files.find(file => ('/' + path(file)).endsWith('/' + name));
  });
  if (!waves.every(file => file !== undefined)) return;
  const tracks = await Promise.all(waves.map(async file => {
    if (file.size <= 44) return;
    const header = new DataView(await file.slice(0, 44).arrayBuffer());
    if (header.getUint32(0) === 0x52494646 && header.getUint32(8) === 0x57415645 &&
        header.getUint32(16, true) === 16 && header.getUint16(20, true) === 1 &&
        header.getUint16(22, true) === 2 && header.getUint32(24, true) === rate &&
        header.getUint16(34, true) === 16 && header.getUint32(36) === 0x64617461 &&
        header.getUint32(40, true) === file.size - 44) return file.slice(44);
  }));
  if (tracks.every(track => track !== undefined)) return identifyTracks(tracks);
}

export function speechWave(tracks: Blob[], cue: SpeechSegment): Blob {
  // Match the desktop cache's whole-second CD seek and round up the final frame.
  const track = tracks[cue.track - 1];
  const start = Math.floor(cue.start_ms / 1000) * rate * frame;
  const length = Math.ceil(cue.length_ms * rate / 1000) * frame;
  if (!track || !Number.isSafeInteger(start) || !Number.isSafeInteger(length) ||
      start < 0 || length <= 0 || start + length > track.size) throw new Error('Invalid disc speech range');
  const header = new DataView(new ArrayBuffer(44));
  header.setUint32(0, 0x52494646); // RIFF
  header.setUint32(4, length + 36, true);
  header.setUint32(8, 0x57415645); // WAVE
  header.setUint32(12, 0x666d7420); // fmt
  header.setUint32(16, 16, true);
  header.setUint16(20, 1, true);
  header.setUint16(22, 2, true);
  header.setUint32(24, rate, true);
  header.setUint32(28, rate * frame, true);
  header.setUint16(32, frame, true);
  header.setUint16(34, 16, true);
  header.setUint32(36, 0x64617461); // data
  header.setUint32(40, length, true);
  return new Blob([header.buffer, track.slice(start, start + length)], {type: 'audio/wav'});
}
