// Included inline only on the published demo and its opted-in multiplayer hub.
// No storage, arbitrary event data, client identifier, room code or URL in a report.
(() => {
  const config = document.currentScript.dataset;
  const hub = config.counts === 'hub';
  if (!hub && location.origin !== config.site) return;
  const params = new URLSearchParams(location.search);
  if (params.has('folder') || params.get('counts') === 'off' ||
      navigator.globalPrivacyControl || navigator.doNotTrack === '1' || navigator.webdriver) return;
  const endpoint = new URL('/api/count', hub ? location.origin : config.endpoint);
  // A split DNS name can resolve to a local device. Never ask for local
  // network access for analytics. Same-origin hub reports stay on the hub.
  const route = endpoint.origin === location.origin ? {} : { targetAddressSpace: 'public' };
  function count(body) {
    try {
      void fetch(endpoint, { ...route, method: 'POST', body, credentials: 'omit', mode: 'cors',
        referrerPolicy: 'no-referrer', redirect: 'error', keepalive: true,
        priority: 'low', signal: AbortSignal.timeout(5000) }).catch(() => {});
    } catch { /* Counts must never interrupt play. */ }
  }
  function source() {
    if (!document.referrer) return 'none';
    const host = new URL(document.referrer).hostname;
    if (/(^|\.)(reddit\.com|redd\.it)$/.test(host)) return 'reddit';
    if (host === 'news.ycombinator.com') return 'hn';
    if (host === 'github.com') return 'github';
    if (/(^|\.)(google\.[a-z.]+|bing\.com|duckduckgo\.com|search\.yahoo\.com)$/.test(host)) return 'search';
    if (/(^|\.)(x\.com|t\.co|bsky\.app|discord\.com|facebook\.com|twitter\.com)$/.test(host)) return 'social';
    return 'other';
  }
  function player() {
    let flew = false, failed = false, leaving = false;
    function failure() {
      if (failed || leaving) return;
      failed = true;
      count(flew ? 'crash' : 'load_error');
    }
    window.addEventListener('pagehide', () => { leaving = true; });
    window.addEventListener('pageshow', () => { leaving = false; });
    window.addEventListener('error', e => {
      if (e instanceof ErrorEvent || e.target instanceof HTMLScriptElement) failure();
    }, true);
    window.addEventListener('unhandledrejection', e => {
      if (e.reason?.name !== 'AbortError') failure();
    });
    window.addEventListener('carpet-play', ({detail}) => {
      if (detail === 'error') failure();
      else if (/^start\.[1-5]$/.test(detail)) {
        count(flew ? detail : 'first.' + detail.at(-1));
        flew = true;
      } else if (/^clear\.[1-5]$/.test(detail)) count(detail);
    });
    count('open');
  }
  if (hub) {
    window.addEventListener('carpet-play', e => {
      if (!(e.target instanceof HTMLIFrameElement)) return;
      if (['flight','complete','load_error','crash'].includes(e.detail)) count('mp.' + e.detail);
    });
  } else if (config.counts === 'player') {
    count('direct.' + source());
    player();
  } else {
    count('visit.' + source());
    // Play now replaces the document without navigating, to preserve audio activation.
    window.observeCarpetPlayer = player;
    const packages = {'windows-x64.zip':'windows','linux-x86_64.tar.gz':'linux',
      'macOS-x64.zip':'mac_intel','macOS-arm64.zip':'mac_arm'};
    document.addEventListener('click', e => {
      const link = e.target.closest?.('a,button');
      if (link?.matches('a.campaign') && !link.hasAttribute('aria-busy')) count('play');
      if (link?.matches('button.multiplayer')) count('multi');
      const file = link?.pathname?.split('/').pop();
      if (file?.startsWith('OpenCarpet2-') && Object.hasOwn(packages, file.slice(12))) count('download.' + packages[file.slice(12)]);
    }, true);
  }
})();
