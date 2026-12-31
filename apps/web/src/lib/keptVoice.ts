/**
 * What was dictated and is not written down yet, kept on this device until it is: the page can be closed, the server
 * can be out of reach. Nothing of it goes anywhere else, and it is forgotten once its words are there, when the person
 * deletes it or signs out, and after a week.
 */
import { refused } from "./offline/device";

export interface KeptVoice {
  id: string;
  /** Whose words: nobody else on this device is shown them. */
  person: string;
  /** Milliseconds. */
  at: number;
  language: string | undefined;
  /** What is written down already. */
  words: string;
  sounds: Blob[];
}
/** Safari has lost blobs kept in its database: their bytes are kept instead. */
type Row = Omit<KeptVoice, "sounds"> & { sounds: { type: string; bytes: ArrayBuffer }[] };

const NAME = "bragnan-voice";
const STORE = "waiting";
const WEEK_MS = 7 * 24 * 3_600_000;

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const asked = indexedDB.open(NAME, 1);
    asked.onupgradeneeded = () => asked.result.createObjectStore(STORE, { keyPath: "id" });
    asked.onsuccess = () => resolve(asked.result);
    asked.onerror = () => reject(asked.error ?? new Error("indexedDB"));
    asked.onblocked = () => reject(new Error("blocked"));
  });
}

async function within<T>(
  mode: IDBTransactionMode,
  work: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE, mode);
      const asked = work(tx.objectStore(STORE));
      tx.oncomplete = () => resolve(asked.result);
      tx.onerror = tx.onabort = () => reject(tx.error ?? new Error("indexedDB"));
    });
  } finally {
    db.close();
  }
}

/** Keeps it, as it is now; false when this device or this instance keeps nothing. */
export async function keepVoice(v: KeptVoice): Promise<boolean> {
  if (refused()) return false;
  try {
    const sounds = await Promise.all(
      v.sounds.map(async (s) => ({ type: s.type, bytes: await s.arrayBuffer() })),
    );
    await within("readwrite", (s) => s.put({ ...v, sounds } satisfies Row));
    return true;
  } catch {
    // A private window, a full disk: it stays in the page.
    return false;
  }
}

export async function dropVoice(id: string): Promise<void> {
  await within("readwrite", (s) => s.delete(id)).catch(() => undefined);
}

/** Everything of everyone: when somebody signs out. */
export async function dropVoices(): Promise<void> {
  if (typeof indexedDB === "undefined") return;
  await within("readwrite", (s) => s.clear()).catch(() => undefined);
}

/** Says that a page works on it, until the page is closed: another one does not show it as waiting. */
export async function holdVoice(id: string): Promise<boolean> {
  if (!navigator.locks) return true;
  return new Promise((resolve) => {
    navigator.locks
      .request(`${NAME}-${id}`, { ifAvailable: true }, (lock) => {
        resolve(lock !== null);
        // Held as long as the page is there.
        return lock ? new Promise<void>(() => undefined) : undefined;
      })
      .catch(() => resolve(false));
  });
}

/** What waits for this person, the oldest first, and that no other page works on. */
export async function voicesOf(person: string, now = Date.now()): Promise<KeptVoice[]> {
  if (typeof indexedDB === "undefined") return [];
  try {
    const rows = await within<Row[]>("readonly", (s) => s.getAll());
    const mine: KeptVoice[] = [];
    for (const row of rows.sort((a, b) => a.at - b.at)) {
      if (now - row.at > WEEK_MS) await dropVoice(row.id);
      else if (row.person === person && (await holdVoice(row.id)))
        mine.push({ ...row, sounds: row.sounds.map((s) => new Blob([s.bytes], { type: s.type })) });
    }
    return mine;
  } catch {
    return [];
  }
}
