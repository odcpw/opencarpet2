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
function offerScreenshot(dialog: HTMLDialogElement, frame: HTMLCanvasElement): void {
  frame.toBlob(image => {
    if (!image || !dialog.open) return;
    const url = URL.createObjectURL(image);
    dialog.addEventListener('close', () => URL.revokeObjectURL(url), { once: true });
    const capture = dialog.querySelector<HTMLElement>('[data-capture]')!;
    const copy = capture.querySelector('button')!;
    const save = capture.querySelector('a')!;
    const hint = capture.querySelector('small')!;
    capture.querySelector('img')!.src = url;
    save.href = url;
    capture.hidden = false;
    if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') return;
    copy.hidden = false;
    save.hidden = true;
    hint.textContent = 'Paste into the GitHub description to upload.';
    copy.onclick = async () => {
      try {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': image })]);
        hint.textContent = 'Copied. Paste in GitHub with Ctrl+V or ⌘V.';
      } catch {
        copy.hidden = true;
        save.hidden = false;
        hint.textContent = 'Clipboard blocked. Save this image and attach it on GitHub.';
        save.focus();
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
    #playtest-feedback-modal{width:min(440px,82vw);max-height:80vh;padding:24px;color:#eee0bd;background:linear-gradient(145deg,#222c34,#13191f);border:1px solid #b89c65;border-radius:10px;box-shadow:0 18px 60px #000b;font:15px/1.5 system-ui,sans-serif}
    #playtest-feedback-modal::backdrop{background:#080d12aa}
    #playtest-feedback-modal h2{margin:0;color:#f5d59b;font:26px Georgia,serif}
    #playtest-feedback-modal a{color:#f6d292;text-underline-offset:3px}
    #playtest-feedback-modal pre{max-height:24vh;overflow:auto;white-space:pre-wrap;color:#c9d5df;font-size:13px}
    #playtest-feedback-modal summary{cursor:pointer}
    #playtest-feedback-modal button{background:#edca8a;color:#19212a;border:0;border-radius:5px;padding:10px 15px;margin:16px 0 0;font:bold 14px system-ui;cursor:pointer}
    #playtest-feedback-modal [data-capture]:not([hidden]){display:flex;align-items:center;gap:14px;margin:16px 0}
    #playtest-feedback-modal [data-capture] img{width:32%;max-height:94px;object-fit:contain;background:#10161b;border-radius:4px}
    #playtest-feedback-modal [data-capture] button{margin:0;background:#35444b;color:#ffe2a8;border:1px solid #997d51}
    #playtest-feedback-modal small{display:block;color:#d4dce1;margin-top:6px}
  </style>
  <h2 id="issue-heading">Report a bug</h2>
  <p>Review the draft in the GitHub tab. Sign in if needed and click <strong>Create</strong> to publish it. Leave out passwords, invites and game files.</p>
  <p><a data-issue target="_blank" rel="noopener noreferrer">Open GitHub draft ↗</a></p>
  <div data-capture hidden>
    <img alt="Captured game screen">
    <div><button type="button" hidden>Copy screenshot</button>
    <a download="game-screenshot.png">Save screenshot</a>
    <small role="status">Attach the saved image on GitHub.</small></div>
  </div>
  <details><summary>View or copy the draft</summary><pre></pre></details>
  <button type="button" autofocus>Back to game</button>`;
  const link = dialog.querySelector<HTMLAnchorElement>('[data-issue]')!;
  link.href = draft.href;
  dialog.querySelector('pre')!.textContent = draft.body;
  // Freeze the frame before opening either UI. PNG encoding runs asynchronously.
  try {
    const frame = options.captureScreenshot?.();
    if (frame) offerScreenshot(dialog, frame);
  } catch { /* Canvas access is optional. */ }
  document.body.append(dialog);
  // Launch during the original click/key event, even if the host has disconnected.
  link.click();
  options.onOpen?.();
  if (document.pointerLockElement) document.exitPointerLock();
  dialog.querySelector<HTMLButtonElement>('[autofocus]')!.onclick = () => dialog.close();
  dialog.addEventListener('keydown', event => event.stopPropagation());
  dialog.addEventListener('close', () => {
    dialog.remove();
    options.onClose?.();
  }, { once: true });
  dialog.showModal();
}
