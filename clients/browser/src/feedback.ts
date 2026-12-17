export interface FeedbackOptions {
  endpoint?: string;
  description?: string;
  onOpen?: () => void;
  onClose?: () => void;
  captureScreenshot?: () => Promise<string | null> | string | null;
}
export interface FeedbackFields {
  author: string;
  category: string;
  title: string;
  description: string;
  context: unknown;
  screenshot_data_url?: string | null;
}

interface OriginalFeedbackStatus {
  level_id?: string | null;
  phase?: string | null;
  next_sequence?: number | null;
  asset_revision?: number | null;
  ready: boolean;
  error?: string | null;
  renderer?: string;
  coop?: { code?: string; player_count: number } | null;
  ai?: unknown;
}

interface OriginalFeedbackTelemetry {
  level_id?: string | null;
  phase?: string | null;
  tick?: bigint | null;
  asset_revision?: number | null;
  error?: string | null;
}

export function missionName(levelId: string | null | undefined): string | null {
  if (!levelId) return null;
  const slug = levelId.split('.').at(-1) || levelId;
  if (slug === 't_klom') return "T’Klom";
  if (slug === 'night_spire') return 'NightSpire';
  return slug.split(/[_-]+/).map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
}

function redactErrorUrls(message: string): string {
  return message.replace(/(https?:\/\/)[^\s/@]+@/gi, '$1')
    .replace(/([?&][\w.%~-]+=)[^&#\s"'<>)]*/g, '$1[redacted]')
    .replace(/(https?:\/\/[^\s"'<>#]+)#[^\s"'<>)]*/gi, '$1');
}

export function buildOriginalFeedbackContext(
  status: OriginalFeedbackStatus | null,
  lastKnown: OriginalFeedbackTelemetry,
  visualPreset: string,
  location: Pick<Location, 'pathname' | 'search'>,
) {
  const levelId = status?.level_id ?? lastKnown.level_id ?? null;
  const frameTick = lastKnown.tick?.toString() ?? null;
  const tick = status?.next_sequence ?? frameTick;
  const error = status?.error || lastKnown.error;
  const { code, ...coop } = status?.coop ?? {};
  return {
    source: 'original-browser',
    error: error ? redactErrorUrls(error) : null,
    mission: levelId,
    level_id: levelId,
    mission_name: missionName(levelId),
    phase: status?.phase ?? lastKnown.phase ?? null,
    tick,
    sequence: tick,
    frame_tick: frameTick,
    asset_revision: status?.asset_revision ?? lastKnown.asset_revision ?? null,
    ready: status?.ready ?? null,
    renderer: status?.renderer ?? null,
    visual: visualPreset === 'tribute' || visualPreset === 'voxel' ? 'living-world'
      : visualPreset === 'indexed' ? 'classic' : visualPreset,
    voxel: visualPreset === 'voxel',
    coop: status?.coop ? { ...coop, has_room_code: Boolean(code) } : null,
    ai: status?.ai ?? null,
    path: location.pathname,
    session_id: new URLSearchParams(location.search).has('sid'),
  };
}

export function installFeedbackErrorCapture(
  page: Pick<Window, 'addEventListener'> = window,
  logger: Pick<Console, 'error'> = console,
) {
  const recentErrors: { timestamp: string; source: string; message: string }[] = [];
  const record = (source: string, ...values: unknown[]) => {
    try {
      const message = redactErrorUrls(values.map(value => {
        try { return String(value); } catch { return '[unprintable error]'; }
      }).join(' ')).slice(0, 300);
      recentErrors.push({ timestamp: new Date().toISOString(), source, message });
      if (recentErrors.length > 8) recentErrors.shift();
    } catch { /* Diagnostics must leave the original error behavior intact. */ }
  };
  const originalError = logger.error;
  logger.error = (...args: unknown[]) => {
    record('console.error', ...args);
    originalError.apply(logger, args);
  };
  page.addEventListener('error', event => record('window.error', event.error ?? event.message));
  page.addEventListener('unhandledrejection', event => record('unhandledrejection', event.reason));
  return () => recentErrors.slice();
}

const MAX_SCREENSHOT_DATA_URL_LEN = 3_500_000;
const SCREENSHOT_DATA_URL_RE = /^data:image\/(?:jpeg|jpg|png);base64,[A-Za-z0-9+/=\r\n]+$/;

/** Resolve the lobby endpoint when the original bridge is accessed directly. */
export function feedbackEndpoint(location: Pick<Location, 'port' | 'hostname'>, endpoint?: string): string {
  if (endpoint) return endpoint;
  if (location.port === '8088') {
    const host = location.hostname.includes(':') && !location.hostname.startsWith('[') ? `[${location.hostname}]` : location.hostname;
    return `http://${host}:8080/api/feedback`;
  }
  return '/api/feedback';
}

export function sanitizeScreenshotDataUrl(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > MAX_SCREENSHOT_DATA_URL_LEN) return undefined;
  return SCREENSHOT_DATA_URL_RE.test(trimmed) ? trimmed : undefined;
}

export function formatFeedback(fields: FeedbackFields): FeedbackFields {
  const clean = (value: string, max: number) => value.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, '').trim().slice(0, max);
  const seen = new WeakSet<object>();
  let context: unknown = null;
  try {
    const text = JSON.stringify(fields.context, (_key, value: unknown) => {
      if (typeof value === 'bigint') return value.toString();
      if (typeof value === 'object' && value !== null) {
        if (seen.has(value)) return '[circular]';
        seen.add(value);
      }
      return value;
    });
    if (text && text.length <= 24000) context = JSON.parse(text) as unknown;
    else if (text) context = { truncated: true };
  } catch { context = { unavailable: true }; }
  const formatted: FeedbackFields = {
    author: clean(fields.author, 100),
    category: clean(fields.category, 100),
    title: clean(fields.title, 200),
    description: clean(fields.description, 16000),
    context,
  };
  const screenshot = sanitizeScreenshotDataUrl(fields.screenshot_data_url);
  if (screenshot) formatted.screenshot_data_url = screenshot;
  return formatted;
}

/** Downscale and encode a canvas snapshot to a compact JPEG data URL. */
export function encodeCanvasScreenshot(source: HTMLCanvasElement, maxWidth = 1280, quality = 0.82): string | null {
  try {
    if (!source.width || !source.height) return null;
    const scale = source.width > maxWidth ? maxWidth / source.width : 1;
    const width = Math.max(1, Math.round(source.width * scale));
    const height = Math.max(1, Math.round(source.height * scale));
    const out = document.createElement('canvas');
    out.width = width;
    out.height = height;
    const ctx = out.getContext('2d');
    if (!ctx) return null;
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, width, height);
    ctx.drawImage(source, 0, 0, width, height);
    return sanitizeScreenshotDataUrl(out.toDataURL('image/jpeg', quality)) ?? null;
  } catch {
    return null;
  }
}

/** Decode and resize an attached/pasted image Blob to a compact JPEG data URL. */
export async function imageBlobToDataUrl(blob: Blob, maxWidth = 1280, quality = 0.82): Promise<string | null> {
  try {
    if (typeof createImageBitmap === 'function') {
      const bitmap = await createImageBitmap(blob);
      try {
        const scale = bitmap.width > maxWidth ? maxWidth / bitmap.width : 1;
        const width = Math.max(1, Math.round(bitmap.width * scale));
        const height = Math.max(1, Math.round(bitmap.height * scale));
        const out = document.createElement('canvas');
        out.width = width;
        out.height = height;
        const ctx = out.getContext('2d');
        if (!ctx) return null;
        ctx.fillStyle = '#000';
        ctx.fillRect(0, 0, width, height);
        ctx.drawImage(bitmap, 0, 0, width, height);
        return sanitizeScreenshotDataUrl(out.toDataURL('image/jpeg', quality)) ?? null;
      } finally {
        bitmap.close();
      }
    }
  } catch {
    // Fall through to FileReader fallback for JPEG/PNG blobs.
  }
  if ((blob.type === 'image/jpeg' || blob.type === 'image/png') && blob.size <= 2_500_000) {
    return await new Promise<string | null>(resolve => {
      const reader = new FileReader();
      reader.onload = () => resolve(sanitizeScreenshotDataUrl(reader.result) ?? null);
      reader.onerror = () => resolve(null);
      reader.readAsDataURL(blob);
    });
  }
  return null;
}

function approximateKb(dataUrl: string): number {
  const comma = dataUrl.indexOf(',');
  const bytes = comma >= 0 ? Math.floor(((dataUrl.length - comma - 1) * 3) / 4) : 0;
  return Math.max(1, Math.round(bytes / 1024));
}

export function installFeedbackHotkey(getContext: () => unknown, options: FeedbackOptions = {}): () => void {
  const listener = (event: KeyboardEvent) => {
    if (event.code !== 'F9' || event.repeat) return;
    event.preventDefault(); event.stopImmediatePropagation();
    openFeedbackModal(getContext(), options);
  };
  window.addEventListener('keydown', listener, true);
  return () => window.removeEventListener('keydown', listener, true);
}

export function openFeedbackModal(context: unknown, options: FeedbackOptions = {}): void {
  if (document.getElementById('playtest-feedback-modal')) return;
  let initialScreenshot: string | null = null;
  let pendingCapture: Promise<string | null> | null = null;
  if (options.captureScreenshot) {
    try {
      const result = options.captureScreenshot();
      if (typeof result === 'string' || result === null) {
        initialScreenshot = sanitizeScreenshotDataUrl(result) ?? null;
      } else {
        pendingCapture = Promise.resolve(result)
          .then(url => sanitizeScreenshotDataUrl(url) ?? null)
          .catch(() => null);
      }
    } catch {
      initialScreenshot = null;
    }
  }
  options.onOpen?.();
  if (document.pointerLockElement) document.exitPointerLock();
  const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = document.createElement('div'); overlay.id = 'playtest-feedback-modal';
  overlay.innerHTML = `<style>
    #playtest-feedback-modal{position:fixed;inset:0;z-index:2147483647;display:grid;place-items:center;background:#090806bb;color:#eee0bd;font:15px/1.4 system-ui,sans-serif}
    #playtest-feedback-modal *{box-sizing:border-box}#playtest-feedback-modal form{width:min(560px,94vw);max-height:94vh;overflow:auto;background:linear-gradient(140deg,#373027,#201b17);border:1px solid #b18c50;border-radius:9px;padding:22px;box-shadow:0 18px 60px #000c}
    #playtest-feedback-modal h2{font:27px Georgia,serif;margin:0 0 10px;color:#e8c784}#playtest-feedback-modal label{display:block;margin:10px 0 4px;color:#dbca9f}#playtest-feedback-modal input:not([type=checkbox]):not([type=file]),#playtest-feedback-modal select,#playtest-feedback-modal textarea{width:100%;background:#161411;color:#f7e9ce;border:1px solid #786344;border-radius:4px;padding:9px;font:inherit}#playtest-feedback-modal textarea{min-height:90px;resize:vertical}#playtest-feedback-modal pre{max-height:100px;overflow:auto;white-space:pre-wrap;overflow-wrap:anywhere;font-size:11px;color:#c8b999}#playtest-feedback-modal button{cursor:pointer;padding:9px 14px;margin:8px 8px 0 0;background:#dfb56d;color:#21170b;border:0;border-radius:4px;font-weight:bold}#playtest-feedback-modal [data-close],#playtest-feedback-modal .fb-shot-btn{background:#544638;color:#f2e5c7}#playtest-feedback-modal .fb-shot-btn{padding:6px 10px;margin:0;font-size:13px;font-weight:600}#playtest-feedback-modal [role=status]{color:#f0cc80}
    #playtest-feedback-modal .fb-shot-box{margin:12px 0;padding:10px 12px;background:#161411;border:1px solid #786344;border-radius:6px}
    #playtest-feedback-modal .fb-shot-row{display:flex;flex-wrap:wrap;align-items:center;gap:8px;justify-content:space-between}
    #playtest-feedback-modal .fb-shot-toggle{display:inline-flex;align-items:center;gap:7px;margin:0;cursor:pointer;color:#f2e5c7;font-weight:600}
    #playtest-feedback-modal .fb-shot-toggle input{width:auto;margin:0;accent-color:#dfb56d}
    #playtest-feedback-modal .fb-shot-actions{display:flex;flex-wrap:wrap;gap:6px;align-items:center}
    #playtest-feedback-modal .fb-shot-preview{display:block;max-width:100%;max-height:190px;object-fit:contain;margin-top:9px;border:1px solid #65543b;border-radius:4px;background:#0a0908}
    #playtest-feedback-modal .fb-shot-preview[hidden],#playtest-feedback-modal [data-shot-clear][hidden]{display:none}
    #playtest-feedback-modal .fb-shot-meta{display:block;margin-top:6px;font-size:12px;color:#c8b999}
  </style><form><h2>Report a bug or idea</h2><label>Category<select name="category"><option>Bug</option><option>Visual / Art</option><option>Controls / Feel</option><option>AI / Wingman</option><option>Multiplayer</option><option>Idea</option></select></label><label>Author<input name="author" maxlength="100" autocomplete="name"></label><label>Short title<input name="title" maxlength="200" required></label><label>Details<textarea name="description" maxlength="16000" required></textarea></label><div class="fb-shot-box"><div class="fb-shot-row"><label class="fb-shot-toggle"><input type="checkbox" name="attach_screenshot"> Attach screenshot</label><div class="fb-shot-actions"><input type="file" accept="image/*" data-shot-file hidden><button type="button" class="fb-shot-btn" data-shot-pick>Choose image…</button><button type="button" class="fb-shot-btn" data-shot-clear hidden>Clear</button></div></div><img class="fb-shot-preview" alt="Screenshot preview" hidden><small class="fb-shot-meta"></small></div><details><summary>Captured context</summary><pre></pre></details><button type="submit">Send feedback</button><button type="button" data-close>Close</button><p role="status" aria-live="polite"></p></form>`;
  document.body.append(overlay);
  const form = overlay.querySelector('form')!;
  if (document.documentElement.hasAttribute('data-standalone')) {
    form.querySelector<HTMLButtonElement>('[type=submit]')!.textContent = 'Save report on this computer';
  }
  const author = form.elements.namedItem('author') as HTMLInputElement;
  const title = form.elements.namedItem('title') as HTMLInputElement;
  const description = form.elements.namedItem('description') as HTMLTextAreaElement;
  const category = form.elements.namedItem('category') as HTMLSelectElement;
  const attachBox = form.elements.namedItem('attach_screenshot') as HTMLInputElement;
  const fileInput = overlay.querySelector<HTMLInputElement>('[data-shot-file]')!;
  const pickBtn = overlay.querySelector<HTMLButtonElement>('[data-shot-pick]')!;
  const clearBtn = overlay.querySelector<HTMLButtonElement>('[data-shot-clear]')!;
  const preview = overlay.querySelector<HTMLImageElement>('.fb-shot-preview')!;
  const shotMeta = overlay.querySelector<HTMLElement>('.fb-shot-meta')!;
  const status = overlay.querySelector<HTMLElement>('[role=status]')!;
  try { author.value = localStorage.getItem('playtest-feedback-author') ?? ''; } catch { /* Storage is optional. */ }
  description.value = options.description ?? '';
  const contextPreview = overlay.querySelector('pre')!;
  contextPreview.textContent = 'Capturing context…';
  const capturedContext = Promise.resolve(context).catch(() => ({ unavailable: true })).then(value =>
    formatFeedback({ author: '', category: '', title: '', description: '', context: value }).context);
  void capturedContext.then(value => {
    contextPreview.textContent = JSON.stringify(value, null, 2);
  });

  let screenshotDataUrl: string | null = null;
  let userEditedScreenshot = false;

  const setScreenshot = (dataUrl: string | null, label: string, fromUser = false) => {
    if (fromUser) userEditedScreenshot = true;
    screenshotDataUrl = dataUrl;
    if (dataUrl) {
      preview.src = dataUrl;
      preview.hidden = false;
      attachBox.disabled = false;
      attachBox.checked = true;
      clearBtn.hidden = false;
      pickBtn.textContent = 'Replace image…';
      shotMeta.textContent = `${label} · ${approximateKb(dataUrl)} KB (or paste with Ctrl+V)`;
    } else {
      preview.removeAttribute('src');
      preview.hidden = true;
      attachBox.checked = false;
      attachBox.disabled = true;
      clearBtn.hidden = true;
      pickBtn.textContent = 'Choose image…';
      fileInput.value = '';
      shotMeta.textContent = label;
    }
  };

  if (initialScreenshot) {
    setScreenshot(initialScreenshot, 'Captured automatically');
  } else if (pendingCapture) {
    setScreenshot(null, 'Capturing screenshot…');
    void pendingCapture.then(dataUrl => {
      if (userEditedScreenshot || !overlay.isConnected) return;
      if (dataUrl) setScreenshot(dataUrl, 'Captured automatically');
      else setScreenshot(null, 'No screenshot attached — paste (Ctrl+V) or choose an image.');
    });
  } else {
    setScreenshot(null, 'No screenshot attached — paste (Ctrl+V) or choose an image.');
  }

  const attachBlob = async (blob: Blob, label: string) => {
    shotMeta.textContent = 'Processing image…';
    const dataUrl = await imageBlobToDataUrl(blob);
    if (!overlay.isConnected) return;
    if (dataUrl) setScreenshot(dataUrl, label, true);
    else shotMeta.textContent = 'Could not read image (use JPEG or PNG).';
  };

  pickBtn.addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', () => {
    const file = fileInput.files?.[0];
    if (file) void attachBlob(file, file.name || 'Attached image');
  });
  clearBtn.addEventListener('click', () => {
    setScreenshot(null, 'Screenshot cleared — paste (Ctrl+V) or choose an image.', true);
  });

  const onPaste = (event: ClipboardEvent) => {
    const items = event.clipboardData?.items;
    if (!items) return;
    for (const item of items) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          void attachBlob(file, 'Pasted screenshot');
          break;
        }
      }
    }
  };
  window.addEventListener('paste', onPaste);

  const close = () => {
    window.removeEventListener('paste', onPaste);
    window.removeEventListener('keydown', onEscape, true);
    overlay.remove();
    options.onClose?.();
    previous?.focus({ preventScroll: true });
  };
  const onEscape = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopImmediatePropagation();
    close();
  };
  window.addEventListener('keydown', onEscape, true);
  overlay.querySelector('[data-close]')!.addEventListener('click', close);
  overlay.addEventListener('keydown', event => event.stopPropagation());
  form.addEventListener('submit', event => {
    event.preventDefault();
    const button = form.querySelector<HTMLButtonElement>('[type=submit]')!;
    if (button.disabled) return;
    const payload = formatFeedback({
      author: author.value,
      category: category.value,
      title: title.value,
      description: description.value,
      context: null,
      screenshot_data_url: attachBox.checked ? screenshotDataUrl : null,
    });
    if (!payload.title || !payload.description) { status.textContent = 'Please enter a title and details.'; return; }
    try { localStorage.setItem('playtest-feedback-author', payload.author); } catch { /* Storage is optional. */ }
    button.disabled = true; status.textContent = 'Saving…';
    void capturedContext
      .then(value => fetch(feedbackEndpoint(window.location, options.endpoint), {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ...payload, context: value }),
      }))
      .then(async response => {
        const result = await response.json() as { id?: string; github_queued?: boolean; local?: boolean; error?: string };
        if (!response.ok) throw new Error(result.error ?? 'Could not save feedback');
        status.textContent = result.local
          ? `Saved on this computer as ${result.id}. Open Reports in the launcher to share it.`
          : `Saved as ${result.id}${result.github_queued ? ' & queued for GitHub!' : '!'}`;
      })
      .catch((error: unknown) => { status.textContent = String(error); })
      .finally(() => { button.disabled = false; });
  });
  title.focus();
}
