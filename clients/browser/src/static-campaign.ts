/** Assets served by the same site as the WASM player. No network game session. */
export const demoRoot = '/play/demo';
export const staticCampaign = typeof location !== 'undefined' && location.pathname.startsWith('/play/');

export function playOpening(clip: 'intro' | 'cut1' = 'intro'): Promise<void> {
  const scenes = clip === 'intro' ? ['welcome', 'intro1', 'intro2'] : [clip];
  const video = document.createElement('video');
  video.playsInline = true;
  video.id = 'original-intro';
  video.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:2147483647;object-fit:contain;background:#000;image-rendering:pixelated;cursor:pointer';
  video.setAttribute('aria-label', 'Magic Carpet II. Click or press Escape to skip this scene.');
  const format = video.canPlayType('video/mp4; codecs="avc1.64001E, mp4a.40.2"') ? 'mp4' : 'webm';
  document.body.append(video);
  document.getElementById('opening-poster')?.remove();
  return new Promise(resolve => {
    let timer = 0;
    const next = () => {
      window.clearTimeout(timer);
      const scene = scenes.shift();
      if (!scene) {
        window.removeEventListener('keydown', key, true);
        video.onended = video.onerror = null;
        video.pause(); video.removeAttribute('src'); video.load(); video.remove();
        resolve();
        return;
      }
      // The native renderer packs these separately. Never seek across the
      // whole story to skip it, even when a server ignores Range requests.
      video.dataset.scene = scene;
      const poster = scene === 'welcome' ? 'welcome' : scene === 'intro2' ? 'title' : undefined;
      if (poster) video.poster = demoRoot + '/' + poster + '.png';
      else video.removeAttribute('poster');
      const failed = () => {
        if (!video.isConnected || video.dataset.scene !== scene) return;
        video.onerror = null;
        if (!poster) { next(); return; }
        video.removeAttribute('src'); video.load();
        timer = window.setTimeout(next, scene === 'welcome' ? 2200 : 4000);
      };
      video.onerror = failed;
      video.src = demoRoot + '/' + scene + '.' + format;
      void video.play().catch(error => {
        if (!video.isConnected || video.dataset.scene !== scene || error.name === 'AbortError') return;
        if (error.name !== 'NotAllowedError') { failed(); return; }
        video.muted = true;
        void video.play().catch(failed);
      });
    };
    const skip = () => { video.muted = false; next(); };
    const key = (event: KeyboardEvent) => {
      if (['Escape', 'Space', 'Enter', 'NumpadEnter'].includes(event.code)) {
        event.stopImmediatePropagation(); event.preventDefault();
        if (!event.repeat) skip();
      }
    };
    window.addEventListener('keydown', key, true);
    video.onended = next;
    video.onclick = skip;
    next();
  });
}
