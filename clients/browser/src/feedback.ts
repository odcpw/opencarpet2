interface FeedbackOptions {
  description?: string;
  onOpen?: () => void;
  onClose?: () => void;
  captureScreenshot?: () => HTMLCanvasElement | null;
}

export interface FeedbackContext {
  runtime: 'WASM' | 'Hosted' | 'Local server' | 'Arena';
  mode: 'Demo' | 'Campaign' | 'Co-op' | 'PvP' | 'Solo';
  level?: string | null;
  phase?: string | null;
  visual?: string;
  tick?: bigint | null;
  players?: number;
  error?: boolean;
}

export function missionName(levelId: string | null | undefined): string | null {
  if (!levelId) return null;
  const slug = levelId.split('.').at(-1) || levelId;
  if (slug === 't_klom') return "T’Klom";
  if (slug === 'night_spire') return 'NightSpire';
  return slug.split(/[_-]+/).map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
}

// Snapshot the rendered canvases only. DOM overlays (including the console) are
// never part of the image. Encode once and use the same PNG for preview and paste.
function offerScreenshot(dialog: HTMLDialogElement, frame: HTMLCanvasElement, link: HTMLAnchorElement): void {
  frame.toBlob(image => {
    if (!image || !dialog.open) return;
    const url = URL.createObjectURL(image);
    dialog.addEventListener('close', () => URL.revokeObjectURL(url), { once: true });
    const capture = dialog.querySelector<HTMLElement>('[data-capture]')!;
    const copy = dialog.querySelector<HTMLButtonElement>('[data-copy]')!;
    const save = dialog.querySelector<HTMLAnchorElement>('[download]')!;
    const hint = capture.querySelector('small')!;
    capture.querySelector('img')!.src = url;
    save.href = url;
    capture.hidden = false;
    if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
      save.hidden = false;
      return;
    }
    copy.hidden = false;
    hint.textContent = 'Optional screenshot. Copy it here, then paste it into the issue with Ctrl+V or ⌘V.';
    copy.onclick = async () => {
      copy.disabled = true;
      link.inert = true;
      hint.textContent = 'Copying screenshot…';
      try {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': image })]);
        hint.textContent = 'Copied. Paste with Ctrl+V or ⌘V in the issue description. Pasting uploads the image.';
      } catch {
        copy.hidden = true;
        save.hidden = false;
        hint.textContent = 'Copy blocked. Save the PNG, then attach it on GitHub.';
        if (dialog.open) save.focus();
      } finally {
        link.inert = false;
        copy.disabled = false;
      }
    };
  }, 'image/png');
}

// Explicitly pick public fields. Status payloads, invite URLs, errors and player names
// can contain credentials or paths. Never serialize them into a GitHub query.
export function issueDraft(context: FeedbackContext, description = '', agent = '') {
  const label = (text?: string | null) => text && /^[a-z0-9_.-]{1,64}$/i.test(text) ? text : undefined;
  const level = label(context.level);
  const visual = context.visual === 'tribute' ? 'Living World'
    : context.visual === 'indexed' ? 'classic' : label(context.visual);
  const version = label(import.meta.env?.VITE_OPENCARPET_VERSION) ?? 'development';
  const browser = agent.match(/(?:Edg|Firefox|Chrome|Version)\/[0-9]+/g)?.at(-1)?.replace('Version/', 'Safari/');
  const platform = agent.match(/Android|iPhone|iPad|Windows|Macintosh|Linux/)?.[0];
  const client = [context.runtime, version, browser, platform].filter(Boolean).join(', ');
  const details = [
    '## Game details', '- Browser (' + client + ')', '- Mode: ' + context.mode,
    level && '- Level: ' + level,
    label(context.phase) && '- Phase: ' + context.phase,
    visual && '- Graphics: ' + visual,
    context.tick != null && '- Tick: ' + context.tick,
    context.players && Number.isInteger(context.players) && '- Players: ' + context.players,
    context.error && '- An error was displayed. Please remove any personal details before adding the error message.',
  ].filter(Boolean).join('\n');
  const repo = context.runtime === 'Arena' ? 'carpetengine' : 'opencarpet2';
  const url = new URL('https://github.com/odcpw/' + repo + '/issues/new');
  url.searchParams.set('title', '[Bug] ' + context.mode + ' / ' + (missionName(level) || 'Browser'));
  const render = (message: string) => {
    const body = '## What happened\n' + message + '\n\n## Steps to reproduce\n1. \n\n## Expected behavior\n\n\n' + details;
    url.searchParams.set('body', body);
    return body;
  };
  // Leave space for sign-in redirects. Truncate only player prose, at code point boundaries.
  const text = description.trim();
  let body = render(text.slice(0, 1800));
  if (url.href.length > 1800 || text.length > 1800) {
    const chars = Array.from(text.slice(0, 1800));
    do {
      chars.length = Math.floor(chars.length * 0.8);
      body = render(chars.join('') + '… [shortened]');
    } while (chars.length && url.href.length > 1800);
  }
  return { href: url.href, body };
}

export function installFeedbackHotkey(getContext: () => FeedbackContext, options: FeedbackOptions = {}): () => void {
  const listener = (event: KeyboardEvent) => {
    if (event.code !== 'F9') return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!event.repeat) openFeedbackModal(getContext(), options);
  };
  window.addEventListener('keydown', listener, true);
  return () => window.removeEventListener('keydown', listener, true);
}

export function openFeedbackModal(context: FeedbackContext, options: FeedbackOptions = {}): void {
  if (document.getElementById('playtest-feedback-modal')) return;
  const draft = issueDraft(context, options.description, navigator.userAgent);
  const dialog = document.createElement('dialog');
  dialog.id = 'playtest-feedback-modal';
  dialog.setAttribute('aria-labelledby', 'issue-heading');
  dialog.innerHTML = `<style>
    #playtest-feedback-modal{box-sizing:border-box;width:min(510px,94vw);max-height:92vh;padding:22px;color:#eee0bd;background:linear-gradient(145deg,#222c34,#13191f);border:1px solid #b89c65;border-radius:10px;box-shadow:0 18px 60px #000b;font:15px/1.5 system-ui,sans-serif}
    #playtest-feedback-modal::backdrop{background:#080d12aa}
    #playtest-feedback-modal h2{margin:0;color:#f5d59b;font:26px Georgia,serif}
    #playtest-feedback-modal pre{max-height:24vh;overflow:auto;white-space:pre-wrap;color:#c9d5df;font-size:13px}
    #playtest-feedback-modal summary{cursor:pointer}
    #playtest-feedback-modal header,#playtest-feedback-modal footer{display:flex;gap:12px;align-items:center;justify-content:space-between;flex-wrap:wrap}
    #playtest-feedback-modal footer{margin-top:18px}
    #playtest-feedback-modal footer>*{flex:1 1 auto}
    #playtest-feedback-modal button,#playtest-feedback-modal a{margin:0;border-radius:5px;padding:10px 15px;background:#35444b;color:#ffe2a8;border:1px solid #997d51;font:bold 14px system-ui;cursor:pointer;text-align:center;text-decoration:none}
    #playtest-feedback-modal [data-back]{font-weight:normal;padding:6px 0;background:none;border:0}
    #playtest-feedback-modal [data-issue]{background:#edca8a;color:#19212a;border-color:#edca8a}
    #playtest-feedback-modal :is(button,a):hover{filter:brightness(1.15)}
    #playtest-feedback-modal :disabled,#playtest-feedback-modal [inert]{opacity:.6}
    #playtest-feedback-modal [data-capture]:not([hidden]){display:flex;align-items:center;gap:14px;margin:16px 0}
    #playtest-feedback-modal [data-capture] img{width:36%;max-height:110px;object-fit:contain;background:#10161b;border-radius:4px}
    #playtest-feedback-modal small{color:#d4dce1;font-size:14px}
  </style>
  <header><h2 id="issue-heading">Report a bug</h2>
    <button data-back type="button">Back to game</button></header>
  <p>Review your draft on GitHub before publishing. Keep passwords, invites and game files private.</p>
  <div data-capture hidden>
    <img alt="Captured game screen">
    <small role="status">Save the PNG, then attach it on GitHub.</small>
  </div>
  <details><summary>View or copy the draft</summary><pre></pre></details>
  <footer>
    <button data-copy type="button" hidden>Copy screenshot</button>
    <a download="game-screenshot.png" hidden>Save screenshot</a>
    <a data-issue target="_blank" rel="noopener noreferrer">Open GitHub issue ↗</a>
  </footer>`;
  const link = dialog.querySelector<HTMLAnchorElement>('[data-issue]')!;
  link.href = draft.href;
  dialog.querySelector('pre')!.textContent = draft.body;
  // Freeze the frame before opening either UI. PNG encoding runs asynchronously.
  try {
    const frame = options.captureScreenshot?.();
    if (frame) offerScreenshot(dialog, frame, link);
  } catch { /* Canvas access is optional. */ }
  document.body.append(dialog);
  options.onOpen?.();
  if (document.pointerLockElement) document.exitPointerLock();
  dialog.querySelector<HTMLButtonElement>('[data-back]')!.onclick = () => dialog.close();
  dialog.addEventListener('keydown', event => event.stopPropagation());
  dialog.addEventListener('close', () => {
    dialog.remove();
    options.onClose?.();
  }, { once: true });
  dialog.showModal();
}
