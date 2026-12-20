// A fetch can succeed before a single byte of the body is available. Keep
// retries around the consumer so an interrupted stream never reaches WASI.
// Each attempt gets a new decoder (and, for the engine, a new compiler).
export async function readCampaignAsset<T>(
  path: string, priority: RequestPriority, consume: (response: Response) => Promise<T>,
  request: typeof fetch = fetch,
): Promise<T> {
  const backoff = [400, 1200];
  for (let attempt = 0; ; attempt++) {
    let delay = backoff[attempt];
    try {
      const response = await request(path, {priority, cache: attempt ? 'reload' : 'default'});
      if (response.ok && response.body) return await consume(response);
      void response.body?.cancel();
      const failure = new Error(`Unable to load ${path} (HTTP ${response.status})`);
      if (delay === undefined || ![408, 429, 500, 502, 503, 504].includes(response.status)) throw failure;
      const after = response.headers.get('Retry-After');
      if (after) {
        const wait = /^\d+$/.test(after) ? Number(after) * 1000 : Date.parse(after) - Date.now();
        if (wait > 30000) throw failure;
        if (wait > delay) delay = wait;
      }
    } catch (error) {
      // Streaming fetch, decompression and JSON parsing report different
      // errors when a connection breaks partway through an asset.
      if (!(error instanceof TypeError || error instanceof SyntaxError ||
        (error instanceof DOMException && error.name === 'NetworkError'))) throw error;
      if (delay === undefined) throw new Error(`Unable to load ${path}. ${error.message}`, {cause: error});
    }
    await new Promise(resolve => setTimeout(resolve, delay));
  }
}
