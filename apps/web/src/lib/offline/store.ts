/** The copies this device keeps (ADR-0245), in IndexedDB: nothing here decides what is kept, only for how long. */

export interface Copy {
  /** The address that was read. */
  key: string;
  /** When, in milliseconds. */
  at: number;
  body: unknown;
}

export interface Store {
  get(key: string): Promise<Copy | undefined>;
  put(copy: Copy): Promise<void>;
  /** Removes the copies older than `before`, then the oldest over `most`. */
  trim(before: number, most: number): Promise<void>;
  clear(): Promise<void>;
}

const NAME = "bragnan-offline";
const COPIES = "copies";

const done = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("the browser refused its storage"));
  });

export class Device implements Store {
  private opened: Promise<IDBDatabase> | null = null;

  private open(): Promise<IDBDatabase> {
    this.opened ??= new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open(NAME, 1);
      request.onupgradeneeded = () =>
        request.result.createObjectStore(COPIES, { keyPath: "key" }).createIndex("at", "at");
      request.onsuccess = () => {
        // A phone may close it behind the app's back: it is opened again at the next read.
        request.result.onclose = () => (this.opened = null);
        resolve(request.result);
      };
      request.onerror = () => reject(request.error ?? new Error("the browser refused its storage"));
    }).catch((e: unknown) => {
      this.opened = null;
      throw e;
    });
    return this.opened;
  }

  private async copies(mode: IDBTransactionMode): Promise<IDBObjectStore> {
    return (await this.open()).transaction(COPIES, mode).objectStore(COPIES);
  }

  async get(key: string) {
    return done<Copy | undefined>((await this.copies("readonly")).get(key));
  }

  async put(copy: Copy) {
    await done((await this.copies("readwrite")).put(copy));
  }

  async trim(before: number, most: number) {
    const copies = await this.copies("readwrite");
    const total = await done(copies.count());
    let over = total - most;
    await new Promise<void>((resolve, reject) => {
      const walk = copies.index("at").openCursor();
      walk.onerror = () => reject(walk.error ?? new Error("the browser refused its storage"));
      walk.onsuccess = () => {
        const at = walk.result;
        if (!at || (over <= 0 && (at.key as number) >= before)) return resolve();
        over--;
        at.delete();
        at.continue();
      };
    });
  }

  async clear() {
    await done((await this.copies("readwrite")).clear());
  }
}
