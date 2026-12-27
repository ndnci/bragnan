import { changeBetween, heard, HERE_MS, SILENT_MS, type Writer } from "@bragnan/client/together";
import { ApiError, unwrap } from "@bragnan/sdk";
import type * as Yjs from "yjs";
import { api } from "./api";
import { LiveSource } from "./liveSource";

/** What is typed travels together for this long. */
const TOGETHER_MS = 200;
/** A cursor that moves is said at most this often. */
const CURSOR_MS = 400;
const LONGEST_WAIT = 15_000;
/** After this many changes, one editor puts them all in one. */
const MANY = 200;

const THEIRS = "from the others";
const MINE = "typed here";

export interface Place {
  start: number;
  end: number;
}

/** What the server does for a room: the tests have their own. */
export interface Wire {
  change(room: string, data: string, whole?: number): Promise<number>;
  saved(room: string, version: number, seq: number): Promise<void>;
  here(room: string, client: string, at: string | null, gone: boolean): void;
  listen(room: string, on: (event: string, data: string) => void): { close: () => void };
}

export interface RoomInfo {
  id: string;
  version: number;
  seq: number;
  saved_seq: number;
}

export interface Hearer {
  /** The text changed by somebody else, or by taking back; with where the cursor is now. */
  onText: (text: string, place: Place | null) => void;
  /** Where the cursor is, before a change of the others. */
  place: () => Place | null;
  onWriters: (writers: Writer[]) => void;
  /** Somebody saved what was written up to then. */
  onSaved: (version: number) => void;
  /** The room gave its place to another. `unsent`: something typed here never left. */
  onOver: (unsent: boolean) => void;
  /** What is typed does not leave; false when it does again. */
  onCut: (cut: boolean) => void;
}

export function toBase64(data: Uint8Array): string {
  let out = "";
  for (let i = 0; i < data.length; i += 0x8000) out += String.fromCharCode(...data.subarray(i, i + 0x8000));
  return btoa(out);
}

export function fromBase64(data: string): Uint8Array {
  return Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
}

/** A text as the first change of a room. */
export function seedOf(Y: typeof Yjs, text: string): string {
  const doc = new Y.Doc();
  doc.getText("text").insert(0, text);
  const seed = toBase64(Y.encodeStateAsUpdate(doc));
  doc.destroy();
  return seed;
}

/**
 * The same text in several editors (ADR-0219). Each change is merged with those of the others whatever the order they come in,
 * so that everyone ends with the same text; the server only passes them on.
 */
export class Together {
  /** This editor, among those of the room. */
  readonly client = crypto.randomUUID();
  /** The version of the file that the room was last saved as. */
  version: number;
  private readonly doc: Yjs.Doc;
  private readonly text: Yjs.Text;
  private readonly undoing: Yjs.UndoManager;
  private readonly source: { close: () => void };
  private pending: Uint8Array[] = [];
  private sending: Promise<void> | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private wait = TOGETHER_MS;
  /** The last change received, and the last one of ours that left. */
  private seen = 0;
  private sent = 0;
  private waiting: (() => void)[] = [];
  private writers: Writer[] = [];
  private at: string | null = null;
  private told = 0;
  private cursorTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly heartbeat: ReturnType<typeof setInterval>;
  private held: string[] | null = null;
  private closed = false;
  /** Until then, the text comes from `ready`: the field does not show this one yet, and its cursor means nothing here. */
  private entered = false;

  constructor(
    private readonly Y: typeof Yjs,
    readonly room: RoomInfo,
    private readonly hearer: Hearer,
    private readonly wire: Wire,
  ) {
    this.version = room.version;
    this.doc = new Y.Doc();
    this.text = this.doc.getText("text");
    this.undoing = new Y.UndoManager(this.text, { trackedOrigins: new Set([MINE]) });
    this.doc.on("update", (update: Uint8Array, origin: unknown) => {
      if (origin === THEIRS) return;
      this.pending.push(update);
      this.later(TOGETHER_MS);
    });
    this.source = wire.listen(room.id, (event, data) => this.hear(event, data));
    this.heartbeat = setInterval(() => this.beat(), HERE_MS);
  }

  /** The text, once everything that was there when one entered has come. */
  async ready(): Promise<string> {
    await this.until(this.room.seq);
    this.entered = true;
    if (!this.closed) this.say();
    return this.text.toString();
  }

  /** The text as it is now in the field, typed here. */
  write(now: string, caret: number): void {
    const edit = changeBetween(this.text.toString(), now, caret);
    if (!edit || this.closed) return;
    this.doc.transact(() => {
      if (edit.remove) this.text.delete(edit.from, edit.remove);
      if (edit.insert) this.text.insert(edit.from, edit.insert);
    }, MINE);
  }

  /** Takes back what was typed here, never what the others wrote. */
  undo(): void {
    this.back(() => this.undoing.undo());
  }

  redo(): void {
    this.back(() => this.undoing.redo());
  }

  private back(go: () => unknown): void {
    const before = this.text.toString();
    go();
    const now = this.text.toString();
    const edit = changeBetween(before, now);
    if (!edit) return;
    const end = edit.from + edit.insert.length;
    this.hearer.onText(now, { start: end, end });
  }

  /** The cursor moved. */
  moved(at: number): void {
    if (this.closed) return;
    this.at = this.placeOf(at);
    if (!this.writers.length || this.cursorTimer) return;
    this.cursorTimer = setTimeout(() => {
      this.cursorTimer = undefined;
      this.say();
    }, CURSOR_MS);
  }

  /** Where the cursor of somebody else is in the text now. */
  whereIs(w: Writer): number | null {
    if (!w.at) return null;
    try {
      const place = this.Y.decodeRelativePosition(fromBase64(w.at));
      return this.Y.createAbsolutePositionFromRelativePosition(place, this.doc)?.index ?? null;
    } catch {
      return null;
    }
  }

  /** While a word is being composed (an accent, a Chinese character), nothing else touches the field. */
  hold(on: boolean): void {
    if (on) {
      this.held ??= [];
      return;
    }
    const changes = this.held ?? [];
    this.held = null;
    for (const data of changes) this.hear("change", data);
  }

  /** What to save: the text, and the last change that is in it. */
  async settle(): Promise<{ text: string; seq: number }> {
    clearTimeout(this.timer);
    await this.flush();
    // What the others sent before the last of ours is on its way.
    await Promise.race([this.until(this.sent), new Promise((done) => setTimeout(done, 3_000))]);
    return { text: this.text.toString(), seq: this.seen };
  }

  /** What `settle` gave is now a version of the file. */
  async saved(version: number, seq: number): Promise<void> {
    this.version = Math.max(this.version, version);
    await this.wire.saved(this.room.id, version, seq);
  }

  /** Leaves the room. What was typed and did not leave yet goes first. */
  close(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.pending.length)
      void this.wire.change(this.room.id, toBase64(this.Y.mergeUpdates(this.pending))).catch(() => undefined); // The page is closing: nobody is there to be told.
    if (this.writers.length) this.wire.here(this.room.id, this.client, null, true);
    clearTimeout(this.timer);
    clearTimeout(this.cursorTimer);
    clearInterval(this.heartbeat);
    this.source.close();
    this.undoing.destroy();
    this.wake();
  }

  private placeOf(index: number): string {
    const place = this.Y.createRelativePositionFromTypeIndex(this.text, Math.min(index, this.text.length));
    return toBase64(this.Y.encodeRelativePosition(place));
  }

  private hear(event: string, data: string): void {
    if (this.closed) return;
    if (event === "over") this.end();
    else if (event === "change") {
      if (this.held) this.held.push(data);
      else this.apply(JSON.parse(data) as { seq: number; data: string });
    } else if (event === "saved") {
      const { version } = JSON.parse(data) as { version: number };
      this.version = Math.max(this.version, version);
      this.hearer.onSaved(version);
    } else if (event === "here")
      this.met(JSON.parse(data) as { client: string; name: string; at?: string | null; gone?: boolean });
  }

  private apply({ seq, data }: { seq: number; data: string }): void {
    const { Y } = this;
    const place = this.entered ? this.hearer.place() : null;
    const [from, to] = place
      ? [place.start, place.end].map((i) => Y.createRelativePositionFromTypeIndex(this.text, i))
      : [];
    const before = this.text.toString();
    Y.applyUpdate(this.doc, fromBase64(data), THEIRS);
    this.seen = Math.max(this.seen, seq);
    const now = this.text.toString();
    if (now !== before && this.entered) {
      const start = from && Y.createAbsolutePositionFromRelativePosition(from, this.doc);
      const end = to && Y.createAbsolutePositionFromRelativePosition(to, this.doc);
      this.hearer.onText(now, start && end ? { start: start.index, end: end.index } : null);
    }
    this.wake();
    this.gather(seq);
  }

  /** A room stays small: whoever wrote one change in so many puts everything in one, once it came back. */
  private gather(seq: number): void {
    if (seq % MANY !== 0 || seq !== this.sent || this.seen < seq) return;
    const whole = toBase64(this.Y.encodeStateAsUpdate(this.doc));
    // When it fails, the one after will do it.
    void this.wire.change(this.room.id, whole, this.seen).catch(() => undefined);
  }

  private met(said: { client: string; name: string; at?: string | null; gone?: boolean }): void {
    if (said.client === this.client) return;
    const known = this.writers.some((w) => w.client === said.client);
    this.writers = heard(this.writers, said, Date.now());
    this.hearer.onWriters(this.writers);
    // Somebody comes in: they do not know who is there.
    if (!known && !said.gone) this.say();
  }

  private say(): void {
    this.told = Date.now();
    this.wire.here(this.room.id, this.client, this.at, false);
  }

  private beat(): void {
    const there = this.writers.filter((w) => Date.now() - w.heard < SILENT_MS);
    if (there.length !== this.writers.length) {
      this.writers = there;
      this.hearer.onWriters(there);
    }
    // Alone, nobody needs to know.
    if (there.length && Date.now() - this.told >= HERE_MS / 2) this.say();
  }

  private wake(): void {
    const waiting = this.waiting;
    this.waiting = [];
    for (const look of waiting) look();
  }

  private until(seq: number): Promise<void> {
    return new Promise((done) => {
      const look = () => {
        if (this.seen >= seq || this.closed) done();
        else this.waiting.push(look);
      };
      look();
    });
  }

  private later(wait: number): void {
    clearTimeout(this.timer);
    if (!this.closed) this.timer = setTimeout(() => void this.flush(), wait);
  }

  private async flush(): Promise<void> {
    if (this.sending) await this.sending;
    if (!this.pending.length || this.closed) return;
    const batch = this.pending;
    this.pending = [];
    this.sending = this.send(batch);
    await this.sending;
    this.sending = null;
    if (this.pending.length) this.later(this.wait);
  }

  private async send(batch: Uint8Array[]): Promise<void> {
    try {
      const seq = await this.wire.change(this.room.id, toBase64(this.Y.mergeUpdates(batch)));
      this.sent = seq;
      if (this.wait > TOGETHER_MS) this.hearer.onCut(false);
      this.wait = TOGETHER_MS;
      // It may have come back before this answer.
      this.gather(seq);
    } catch (e) {
      this.pending = [...batch, ...this.pending];
      if (e instanceof ApiError && (e.status === 404 || e.status === 403)) {
        this.end();
        return;
      }
      // It is kept, and sent again with what is typed meanwhile, for as long as the page is open.
      this.wait = Math.min(Math.max(this.wait, 500) * 2, LONGEST_WAIT);
      this.hearer.onCut(true);
    }
  }

  private end(): void {
    if (this.closed) return;
    const unsent = this.pending.length > 0;
    this.pending = [];
    this.writers = [];
    this.close();
    this.hearer.onOver(unsent);
  }
}

const path = (room: string) => ({ params: { path: { room } } });

const server: Wire = {
  change: async (room, data, whole) => {
    const kept = await unwrap(
      api.POST("/api/v1/files/together/{room}/changes", {
        ...path(room),
        body: { data, whole },
        // The last letters typed before leaving the page still go, when they are few (a limit of browsers).
        keepalive: data.length < 50_000,
      }),
    );
    return kept.seq;
  },
  saved: async (room, version, seq) => {
    await unwrap(api.POST("/api/v1/files/together/{room}/saved", { ...path(room), body: { version, seq } }));
  },
  here: (room, client, at, gone) => {
    const said = api.POST("/api/v1/files/together/{room}/here", {
      ...path(room),
      body: { client, at, gone },
      keepalive: true,
    });
    void unwrap(said).catch(() => undefined); // Said again soon.
  },
  listen: (room, on) => {
    const source = new LiveSource(`/api/v1/files/together/${room}/events`, true);
    for (const event of ["change", "saved", "here", "over"])
      source.addEventListener(event, (e) => on(event, (e as MessageEvent<string>).data));
    return source;
  },
};

/** Enters the room of a file, made with the text of its present version when nobody is writing. */
export async function enter(
  file: string,
  opened: { version: number; text: string },
  hearer: Hearer,
  replaces?: string,
): Promise<Together> {
  const Y = await import("yjs");
  const room = await unwrap(
    api.POST("/api/v1/files/{id}/together", {
      params: { path: { id: file } },
      body: { version: opened.version, seed: seedOf(Y, opened.text), replaces },
    }),
  );
  return new Together(Y, room, hearer, server);
}

/** Leaves what was not saved in a room, for everyone there: each one comes back to this version of the file. */
export async function startOver(
  file: string,
  opened: { version: number; text: string },
  room: string,
): Promise<void> {
  const Y = await import("yjs");
  await unwrap(
    api.POST("/api/v1/files/{id}/together", {
      params: { path: { id: file } },
      body: { version: opened.version, seed: seedOf(Y, opened.text), replaces: room },
    }),
  );
}
