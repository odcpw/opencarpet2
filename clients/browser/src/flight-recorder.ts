/** A tap after the campaign's volume and speech ducking, before device output. */
export class FlightMix {
  private bus?: GainNode;

  output = (context: AudioContext): AudioNode => {
    if (!this.bus) {
      this.bus = context.createGain();
      this.bus.connect(context.destination);
    }
    return this.bus;
  };

  attach(stream: MediaStream): () => void {
    const bus = this.bus;
    if (!bus || !(bus.context instanceof AudioContext)) throw new Error('Game audio unavailable');
    const tap = bus.context.createMediaStreamDestination();
    bus.connect(tap);
    for (const track of tap.stream.getAudioTracks()) stream.addTrack(track);
    return () => bus.disconnect(tap);
  }
}

const MAX_BYTES = 256 * 1024 * 1024;
const MAX_SECONDS = 300;

// Prefer widely playable files. Some Linux builds have H.264 but no AAC encoder.
export function recorderFormat(supports: (type: string) => boolean): string | undefined {
  return ['video/mp4;codecs=avc1.420028,mp4a.40.2', 'video/webm;codecs=vp8,opus', 'video/webm']
    .find(supports);
}

export function installFlightRecorder(canvas: HTMLCanvasElement, tools: Element, mix: FlightMix,
  inFlight: () => boolean, activate: () => void, setRecording: (active: boolean) => void) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = 'Record flight';
  button.title = 'Shift+F8 · Record up to five minutes of game video and sound';
  const retry = document.createElement('a');
  retry.textContent = 'Save last clip';
  retry.hidden = true;
  tools.append(button, retry);
  const badge = document.createElement('output');
  badge.id = 'flight-status';
  badge.hidden = true;
  canvas.parentElement!.append(badge);
  let hide = 0;
  function status(text: string, transient = false) {
    window.clearTimeout(hide);
    badge.textContent = text;
    badge.hidden = false;
    if (transient) hide = window.setTimeout(() => { badge.hidden = true; }, 4200);
  }

  let active: MediaRecorder | undefined;
  let saved = Promise.resolve();
  function finish() {
    if (active && active.state !== 'inactive') {
      button.disabled = true;
      active.stop();
    }
    return saved;
  }

  function toggle() {
    if (active) { void finish(); return; }
    if (!inFlight()) { status('Start a flight to record', true); return; }
    if (!canvas.captureStream || typeof MediaRecorder === 'undefined') {
      status('Recording is unavailable in this browser', true); return;
    }
    let stream: MediaStream | undefined, detach: (() => void) | undefined;
    function release() {
      detach?.();
      stream?.getTracks().forEach(track => track.stop());
      active = undefined;
      setRecording(false);
      button.disabled = false;
      button.textContent = 'Record flight';
    }
    try {
      activate();
      setRecording(true);
      stream = canvas.captureStream(30);
      detach = mix.attach(stream);
      const mimeType = recorderFormat(type => MediaRecorder.isTypeSupported(type));
      const rec = new MediaRecorder(stream, { mimeType, videoBitsPerSecond: 9_000_000, audioBitsPerSecond: 160_000 });
      let bytes = 0, failed = false;
      const chunks: Blob[] = [];
      const start = performance.now();
      const stamp = new Date().toISOString().slice(0, 19).replace(/[T:]/g, '-');
      function clock() {
        const seconds = Math.floor((performance.now() - start) / 1000);
        status(`● REC  ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2,'0')}`);
        if (seconds >= MAX_SECONDS) void finish();
      }
      rec.ondataavailable = ({data}) => {
        if (!data.size) return;
        chunks.push(data);
        bytes += data.size;
        if (bytes >= MAX_BYTES) void finish();
      };
      rec.onerror = () => { failed = true; void finish(); };
      stream.getVideoTracks()[0]?.addEventListener('ended', finish, { once: true });
      rec.start(1000);
      active = rec;
      button.textContent = 'Stop & save';
      clock();
      const timer = window.setInterval(clock, 1000);
      saved = new Promise(resolve => {
        rec.onstop = () => {
          clearInterval(timer);
          release();
          if (bytes) {
            const type = chunks[0]!.type || rec.mimeType;
            const clip = new Blob(chunks, { type });
            if (retry.href) URL.revokeObjectURL(retry.href);
            retry.href = URL.createObjectURL(clip);
            retry.download = 'Living-World-' + stamp + (type.startsWith('video/mp4') ? '.mp4' : '.webm');
            retry.hidden = false;
            retry.click();
          }
          status(failed || !bytes ? 'Recording interrupted' : 'Flight ready · F10 to save again', true);
          resolve();
        };
      });
    } catch (error) {
      release();
      status('Could not start flight recording', true);
      console.warn('Flight recorder', error);
    }
  }

  button.addEventListener('click', toggle);
  window.addEventListener('keydown', event => {
    if (event.code !== 'F8' || !event.shiftKey || event.ctrlKey || event.altKey || event.metaKey) return;
    if (!active && !inFlight()) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!event.repeat) toggle();
  }, true);
  window.addEventListener('beforeunload', event => {
    if (active) { event.preventDefault(); event.returnValue = true; }
  });
  return { finish };
}
