import { CampaignMeter } from './campaign-meter';

/** Assets served by the same site as the WASM player. No network game session. */
export const demoRoot = '/play/demo';
export const staticCampaign = typeof location !== 'undefined' && location.pathname.startsWith('/play/');

export const meter = staticCampaign ? new CampaignMeter() : undefined;

export function saveData(): boolean {
  const connection = (navigator as Navigator & { connection?: { saveData?: boolean; effectiveType?: string } }).connection;
  return !!connection?.saveData || !!connection?.effectiveType?.endsWith('2g');
}

let opening: { welcome: Promise<void>; buffered: Promise<void>; done: Promise<void> } | undefined;
export function startOpening() {
  if (opening) return opening;
  let startPlayer!: () => void, startEngine!: () => void;
  const welcome = new Promise<void>(resolve => { startPlayer = resolve; });
  const buffered = new Promise<void>(resolve => { startEngine = resolve; });
  const done = playOpening('intro', startPlayer, startEngine).then(() => meter?.wait('menu'));
  return opening = { welcome, buffered, done };
}

export function playOpening(clip: 'intro' | 'cut1', startPlayer?: () => void, startEngine?: () => void): Promise<void> {
  const scenes = clip === 'intro' ? ['welcome', 'intro1', 'intro2'] : [clip];
  const video = document.createElement('video');
  video.playsInline = true;
  video.id = 'original-intro';
  video.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:2147483646;object-fit:contain;background:#000;image-rendering:pixelated;cursor:pointer';
  video.setAttribute('aria-label', 'Magic Carpet II. Click or press Escape to skip this scene.');
  const format = video.canPlayType('video/mp4; codecs="avc1.64001E, mp4a.40.2"') ? 'mp4' : 'webm';
  document.body.append(video);
  // The title is a separate short clip. Fetch it during the last part of
  // the story so the transition doesn't start with an empty media buffer.
  let titleRequest: AbortController | undefined, titleURL: string | undefined;
  const title = demoRoot + '/intro2.' + format;
  video.ontimeupdate = () => {
    if (video.dataset.scene !== 'intro1' || video.duration - video.currentTime > 24) return;
    if (!video.buffered.length || video.buffered.end(0) < Math.min(video.duration - 0.05, video.currentTime + 12)) return;
    video.ontimeupdate = null;
    if (saveData()) return;
    titleRequest = new AbortController();
    const {signal} = titleRequest;
    void fetch(title, {signal, priority: 'low'}).then(async response => {
      if (!response.ok) return;
      const blob = await response.blob();
      if (!signal.aborted) titleURL = URL.createObjectURL(blob);
    }).catch(() => { /* A skip or network error leaves normal video playback available. */ });
  };
  const buffered = () => {
    if (video.dataset.scene !== 'intro1' || video.paused) return;
    // Reserve more of the story if the connection takes time to fill the
    // buffer. A complete download or a skip to the title never has to wait.
    const headStart = Math.min(24, Math.max(12, 2 * video.currentTime));
    for (let i = 0; i < video.buffered.length; i++) {
      const end = video.buffered.end(i);
      if (video.buffered.start(i) <= video.currentTime &&
          (end - video.currentTime >= headStart || end >= video.duration - 0.05)) startEngine?.();
    }
  };
  video.onprogress = buffered;
  video.onwaiting = () => meter?.wait('film');
  video.onplaying = () => {
    meter?.hide();
    startPlayer?.();
    if (video.dataset.scene === 'intro2') startEngine?.();
    buffered();
  };
  document.getElementById('opening-poster')?.remove();
  return new Promise(resolve => {
    let timer = 0;
    // A direct link or reload may have no user gesture. Stay on the card
    // until Play instead of muting every scene that reuses this element.
    const play = document.createElement('button');
    play.id = 'opening-play';
    play.textContent = '▶  Play';
    play.style.cssText = 'position:fixed;z-index:2147483647;bottom:max(3dvh,env(safe-area-inset-bottom));' +
      'left:50%;transform:translateX(-50%);color:#ffe4a5;background:#091b22;border:1px solid #b89250;' +
      'padding:.65rem 2rem;letter-spacing:.08em';
    const hidePlay = () => { play.remove(); video.style.height = '100%'; };
    const next = () => {
      window.clearTimeout(timer);
      hidePlay();
      titleRequest?.abort();
      const scene = scenes.shift();
      meter?.hide();
      if (scene !== 'welcome') startPlayer?.();
      if (!scene) {
        startEngine?.();
        video.onwaiting = video.onplaying = video.onprogress = video.ontimeupdate = null;
        window.removeEventListener('keydown', key, true);
        video.onended = video.onerror = null;
        video.pause(); video.removeAttribute('src'); video.load(); video.remove();
        if (titleURL) URL.revokeObjectURL(titleURL);
        resolve();
        return;
      }
      // The native renderer packs these separately. Never seek across the
      // whole story to skip it, even when a server ignores Range requests.
      video.dataset.scene = scene;
      meter?.wait('film');
      const poster = scene === 'welcome' ? 'welcome' : scene === 'intro2' ? 'title' : undefined;
      if (poster) video.poster = demoRoot + '/' + poster + '.png';
      else video.removeAttribute('poster');
      const failed = () => {
        if (!video.isConnected || video.dataset.scene !== scene) return;
        meter?.hide();
        video.onerror = null;
        if (!poster) { next(); return; }
        video.removeAttribute('src'); video.load();
        timer = window.setTimeout(next, scene === 'welcome' ? 2200 : 4000);
      };
      video.onerror = failed;
      video.src = scene === 'intro2' && titleURL ? titleURL : demoRoot + '/' + scene + '.' + format;
      const start = () => {
        hidePlay();
        void video.play().catch(error => {
          if (!video.isConnected || video.dataset.scene !== scene || error.name === 'AbortError') return;
          if (error.name !== 'NotAllowedError') { failed(); return; }
          meter?.hide();
          video.style.height = 'calc(100% - 80px - env(safe-area-inset-bottom))';
          document.body.append(play);
          play.focus({preventScroll: true});
        });
      };
      play.onclick = start;
      start();
    };
    const skip = () => { if (play.isConnected) play.click(); else next(); };
    const key = (event: KeyboardEvent) => {
      if (['Escape', 'Space', 'Enter', 'NumpadEnter'].includes(event.code)) {
        event.stopImmediatePropagation(); event.preventDefault();
        if (!event.repeat) {
          if (event.code === 'Escape') next();
          else skip();
        }
      }
    };
    window.addEventListener('keydown', key, true);
    video.onended = next;
    video.onclick = skip;
    next();
  });
}
