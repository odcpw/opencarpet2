import type { OwnerFiles } from './owner-campaign';
import type { LocalReply } from './original-local-runtime';
import type { DownloadPlan, MissionArt, TransferProgress } from './campaign-downloads';

type StorageStatus = 'saved' | 'failed' | 'unavailable';
export interface CampaignReceiver {
  plan: () => DownloadPlan;
  living: () => boolean;
  progress: (transfer: TransferProgress) => void;
  art: (art: MissionArt) => void;
  storageStatus: (state: StorageStatus) => void;
}

/** Worker transport for the same Original renderer and input API. */
export function createLocalGameClient(base?: string, owner?: OwnerFiles, campaign?: CampaignReceiver) {
  const worker = new Worker(new URL('./original-local-worker.ts', import.meta.url), { type: 'module' });
  let nextId = 0;
  let failed: Error | null = null;
  const pending = new Map<number, {
    reject: (error: Error) => void; resolve: (reply: LocalReply) => void; touch?: () => void;
  }>();
  worker.onmessage = ({ data }: MessageEvent<LocalReply & {
    id: number; storageStatus?: StorageStatus; progress?: TransferProgress; art?: MissionArt;
  }>) => {
    if (data.storageStatus) campaign?.storageStatus(data.storageStatus);
    else if (data.progress) {
      for (const request of pending.values()) request.touch?.();
      campaign?.progress(data.progress);
    } else if (data.art) campaign?.art(data.art);
    else pending.get(data.id)?.resolve(data);
  };
  worker.onerror = event => {
    failed = new Error(event.message || 'Local game worker failed');
    for (const request of pending.values()) request.reject(failed);
  };
  const request: typeof fetch = async (input, options) => {
    if (failed) throw failed;
    const url = typeof input === 'string' ? input : input instanceof URL ? input.pathname + input.search : input.url;
    if (!url.startsWith('/original-api/')) throw new Error('Invalid local game URL');
    if (options?.body != null && typeof options.body !== 'string') throw new Error('Invalid local game body');
    const id = ++nextId;
    const signal = options?.signal;
    signal?.throwIfAborted();
    const abort = () => pending.get(id)?.reject(new Error('Local game request timed out'));
    // The initial status and mission admission can include large downloads.
    // Bound inactivity for those operations, preserving explicit deadlines elsewhere.
    let idle = 0;
    const touch = campaign && !signal ? () => {
      clearTimeout(idle);
      idle = window.setTimeout(abort, 180000);
    } : undefined;
    try {
      const reply = await new Promise<LocalReply>((resolve, reject) => {
        pending.set(id, { resolve, reject, touch });
        touch?.();
        signal?.addEventListener('abort', abort, { once: true });
        worker.postMessage({ id, base, plan: id === 1 ? campaign?.plan() : undefined,
          living: (url === '/original-api/control' || url === '/original-api/frontend') && campaign?.living(),
          owner: id === 1 ? owner : undefined, path: url.slice('/original-api'.length), body: options?.body });
      });
      return new Response(reply.body ?? null, { status: reply.status ?? 200, headers: reply.headers });
    } finally {
      clearTimeout(idle);
      signal?.removeEventListener('abort', abort);
      pending.delete(id);
    }
  };
  let sequence = 0;
  return {
    request,
    retryStorage() { worker.postMessage({ control: { action: 'retry_storage' } }); },
    sendControl(control: object) {
      if (failed) throw failed;
      worker.postMessage({ control });
    },
    sendInput(command: object) {
      if (failed) throw failed;
      worker.postMessage({ input: command, sequence: ++sequence });
      return sequence;
    },
  };
}
