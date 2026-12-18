import { Directory, File } from '@bjorn3/browser_wasi_shim';

const preferences = 'player-preferences.json';
const names = [preferences, ...Array.from({length: 8}, (_, i) => 'slot-' + (i + 1) + '.json')];

// Rust publishes each validated profile file by atomic rename. Mirror only
// replaced files so another tab saving a different slot cannot lose its work.
export class CampaignProfile {
  readonly directory = new Directory([]);
  private readonly slots = new Directory([]);
  private readonly published = new Map<string, File>();

  // A failed transaction leaves all its files dirty. Avoid retrying the
  // same write on every menu frame until the user retries or saves again.
  private attempted = new Map<string, File>();
  private constructor(private readonly db: IDBDatabase) {
    this.directory.contents.set('slots', this.slots);
    db.onversionchange = () => db.close();
  }

  private folder(name: string) { return name === preferences ? this.directory : this.slots; }

  static async open(owner: boolean): Promise<CampaignProfile> {
    // The two package sets have different installed-game identities.
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open(owner ? 'opencarpet2-owner' : 'opencarpet2-demo', 1);
      request.onupgradeneeded = () => request.result.createObjectStore('profile');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    const profile = new CampaignProfile(db);
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction('profile');
      tx.onabort = () => reject(tx.error);
      tx.oncomplete = () => resolve();
      for (const name of names) {
        const request = tx.objectStore('profile').get(name);
        request.onsuccess = () => {
          if (!(request.result instanceof Uint8Array)) return;
          const file = new File(request.result);
          profile.folder(name).contents.set(name, file);
          profile.published.set(name, file);
        };
      }
    });
    return profile;
  }

  flush(retry = false): Promise<void> | undefined {
    const changed: [string, File][] = [];
    for (const name of names) {
      const file = this.folder(name).contents.get(name);
      if (file instanceof File && file !== this.published.get(name)) changed.push([name, file]);
    }
    if (!changed.length || (!retry && changed.every(([key, file]) => this.attempted.get(key) === file))) return;
    this.attempted = new Map(changed);
    return new Promise<void>((resolve, reject) => {
      const tx = this.db.transaction('profile', 'readwrite');
      tx.onabort = () => reject(tx.error);
      tx.oncomplete = () => {
        for (const [name, file] of changed) this.published.set(name, file);
        this.attempted.clear();
        resolve();
      };
      try {
        for (const [name, file] of changed) tx.objectStore('profile').put(file.data, name);
      } catch (error) {
        // Synchronous failures may leave earlier writes queued.
        try { tx.abort(); } catch { /* The transaction already ended. */ }
        reject(error);
      }
    });
  }
}
