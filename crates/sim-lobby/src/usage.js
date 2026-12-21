// Included inline only on the published demo and its opted-in multiplayer hub.
// No storage, arbitrary event data, client identifier, room code or URL in a report.
(() => {
  const config = document.currentScript.dataset;
  const hub = config.counts === 'hub';
  if (!hub && location.origin !== config.site) return;
  const params = new URLSearchParams(location.search);
  if (params.has('folder') || ['off','test'].includes(params.get('counts')) ||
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
  // Never forward error messages, function names or URLs. Only keep numeric
  // coordinates in this build's same-origin player bundles, at most four.
  function signature(error, fallback) {
    const frames = [];
    let kind = fallback;
    try {
      const names = {RuntimeError:'wasm', TypeError:'type', RangeError:'range',
        ReferenceError:'reference', TimeoutError:'timeout', NetworkError:'network',
        QuotaExceededError:'storage', SecurityError:'storage'};
      const name = String(error?.name);
      const message = String(error?.message ?? '').slice(0, 256);
      if (/webgl|graphics context|shader|texture size/i.test(message)) kind = 'graphics';
      else if (/failed to fetch|network|load failed|connection lost/i.test(message)) kind = 'network';
      else if (Object.hasOwn(names, name)) kind = names[name];
      for (const line of String(error?.stack ?? '').slice(0, 4096).split('\n').slice(0, 14)) {
        const m = /(?:^|[@( ])(https?:\/\/[^/?#\s]+)\/(?:play\/)?assets\/(original-local-worker|original|quake-console|static-campaign)-[\w-]{8}\.js:([1-9]\d{0,6}):([1-9]\d{0,6})\)?$/.exec(line);
        if (!m || m[1] !== location.origin) continue;
        const mod = {'original-local-worker':'w',original:'p','quake-console':'c','static-campaign':'s'}[m[2]];
        frames.push(mod + m[3] + ':' + m[4]);
        if (frames.length === 4) break;
      }
    } catch { /* Even unusual thrown values cannot interfere with the game. */ }
    return kind + '.' + (frames.join(',') || 'none');
  }

  function watchFailures(view, stage, report) {
    let fatal = false, sampled = false, leaving = false, pending;
    function flush() {
      if (!pending || fatal) return;
      const {where, trace, tick} = pending;
      pending = undefined;
      const advanced = Number(view.originalMetrics?.render_tick) > tick;
      report(advanced ? 'continued' : 'unknown', where, trace);
    }
    function observe(error, kind = 'other', stopped = false) {
      if (leaving || fatal || (!stopped && sampled)) return;
      const where = stage();
      const trace = signature(error, kind);
      if (stopped) {
        fatal = true;
        pending = undefined;
        report('fatal', where, trace);
      } else {
        // An uncaught exception alone is not proof that the game stopped.
        sampled = true;
        pending = {where, trace, tick: Number(view.originalMetrics?.render_tick ?? 0)};
        view.setTimeout(flush, 2500);
      }
    }
    view.addEventListener('pagehide', () => { leaving = true; flush(); });
    view.addEventListener('pageshow', () => { leaving = false; });
    view.addEventListener('carpet-fatal', e => observe(e.detail, 'other', true));
    view.addEventListener('error', e => {
      if (e.target?.tagName === 'SCRIPT') observe(e.error, 'script', e.target.type === 'module');
      else if (e instanceof view.ErrorEvent) observe(e.error);
    }, true);
    view.addEventListener('unhandledrejection', e => {
      if (e.reason?.name !== 'AbortError') observe(e.reason);
    });
  }

  let clickTime;
  function player() {
    let flew = false, stage = 'open';
    const seen = new Set();
    const start = clickTime ?? performance.now();
    function reached(next) {
      stage = next;
      if (seen.has(next) || flew) return;
      seen.add(next);
      const dt = performance.now() - start;
      const band = [1,3,5,10,30,60].find(s => dt <= s * 1000) ?? 'more';
      count('step.' + next + '.' + band);
    }
    watchFailures(window, () => stage, (severity, where, trace) => {
      count(['fault', severity, where, trace].join('.'));
    });
    window.addEventListener('pagehide', e => {
      if (!flew && !e.persisted) count('exit.' + stage);
    });
    document.addEventListener('playing', e => {
      if (e.target.id !== 'original-intro') return;
      const scene = e.target.dataset.scene;
      if (scene === 'welcome' || scene === 'intro1') reached('intro');
      if (scene === 'intro2') reached('title');
    }, true);
    window.addEventListener('carpet-play', ({detail}) => {
      if (['menu','map','load'].includes(detail)) reached(detail);
      else if (/^start\.[1-5]$/.test(detail)) {
        reached('flight');
        count(flew ? detail : 'first.' + detail.at(-1));
        flew = true;
      } else if (/^clear\.[1-5]$/.test(detail)) count(detail);
    });
    count('open');
    reached('open');
  }

  if (hub) {
    let socket, active, timer;
    const frames = new WeakMap();
    const reported = new Set();
    function step(value) {
      if (socket?.readyState !== 1 || reported.has(value)) return;
      reported.add(value);
      try { socket.send(JSON.stringify({type:'diagnostic', step:value})); } catch {}
    }
    window.demoRoomStep = (current, value, frame) => {
      if (value === 'loading') {
        clearTimeout(timer);
        socket = current;
        active = undefined;
        reported.clear();
      }
      if (socket !== current) return;
      step(value);
      if (value === 'display') {
        active = frame;
        frames.get(frame)?.();
        timer = setTimeout(() => {
          if (frame === active && !reported.has('flight') && !reported.has('failed') &&
              !reported.has('script')) step('stalled');
        }, 20000);
      }
      if (value === 'return') { clearTimeout(timer); active = undefined; }
    };
    window.watchDemoFrame = (view, frame) => {
      // A prepared iframe can fail before Launch. Only report it if it
      // actually becomes the selected game, never for a discarded preview.
      let pending;
      const flush = () => {
        if (!pending || frame !== active) return;
        const [severity, where, trace] = pending;
        pending = undefined;
        if (severity === 'fatal') step(trace.startsWith('script.') ? 'script' : 'failed');
        count(['mp', 'fault', severity, where, trace].join('.'));
      };
      frames.set(frame, flush);
      watchFailures(view, () => frame === active && reported.has('flight') ? 'flight' : 'load',
        (...args) => { pending = args; flush(); });
      if (view.PerformanceObserver) {
        const observer = new view.PerformanceObserver(list => {
          if (frame === active && list.getEntriesByName('first-flight-paint').length) {
            step('paint');
            observer.disconnect();
          }
        });
        observer.observe({entryTypes:['mark']});
      }
    };
    window.addEventListener('pagehide', () => { if (active) step('hidden'); });
    window.addEventListener('carpet-play', e => {
      if (!(e.target instanceof HTMLIFrameElement) || e.target !== active) return;
      if (!['module','stream','flight','complete','lost','resumed'].includes(e.detail)) return;
      if (reported.has(e.detail)) return;
      step(e.detail);
      if (e.detail === 'flight' || e.detail === 'complete') count('mp.' + e.detail);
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
      if (link?.matches('a.campaign') && !link.hasAttribute('aria-busy')) {
        clickTime = performance.now();
        count('play');
      }
      if (link?.matches('button.multiplayer')) count('multi');
      const file = link?.pathname?.split('/').pop();
      if (file?.startsWith('OpenCarpet2-') && Object.hasOwn(packages, file.slice(12))) count('download.' + packages[file.slice(12)]);
    }, true);
  }
})();
