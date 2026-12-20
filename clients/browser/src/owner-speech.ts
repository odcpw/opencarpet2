import type { SpeechSegment } from './original-speech';

const sector = 2352, rate = 44100, frame = 4;
const path = (file: File) => (file.webkitRelativePath || file.name).toLowerCase();

// Disc audio is stereo PCM16. Blob slices keep the image on disk and never upload it.
export async function ownerSpeech(files: File[], image?: File): Promise<Blob[] | undefined> {
  const cfg = image && files.find(file => path(file) === path(image).replace(/mc2\.dat$/, 'mc2.cfg'));
  if (image && cfg && cfg.size < 65536 && image.size % sector === 0) {
    const starts = Array.from((await cfg.text()).matchAll(/^\s*INDEX\s+01\s+(\d+):(\d+):(\d+)\s*$/gmi),
      ([, m, s, f]) => ((Number(m) * 60 + Number(s)) * 75 + Number(f)) * sector);
    starts.push(image.size);
    if (starts.length === 29 && starts[0] === 0 && starts.every((n, i) => !i || starts[i - 1]! < n))
      return starts.slice(1, -1).map((start, i) => image.slice(start, starts[i + 2]));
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
  if (tracks.every(track => track !== undefined)) return tracks;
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
