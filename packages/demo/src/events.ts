// `EventSource` for the demo: plays a recorded event stream at a reading pace. An answer arrives
// a few words at a time, as the real stream's `message.delta` events do. Those of the recording are
// left out: the whole message says the same, and may have been translated.

import type { DemoApi } from "./api";

interface Block {
  id: string;
  type: string;
  data: string;
}

/** Splits an event stream into its events. */
export function blocks(text: string): Block[] {
  const out: Block[] = [];
  for (const raw of text.split(/\n\n+/)) {
    let id = "";
    let type = "message";
    const data: string[] = [];
    for (const line of raw.split("\n")) {
      if (line.startsWith("id:")) id = line.slice(3).trim();
      else if (line.startsWith("event:")) type = line.slice(6).trim();
      else if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
    }
    if (data.length > 0) out.push({ id, type, data: data.join("\n") });
  }
  return out;
}

/** The answer's text in pieces of a few words. */
export function pieces(text: string, size = 24): string[] {
  const out: string[] = [];
  let current = "";
  for (const word of text.split(/(?<=\s)/)) {
    current += word;
    if (current.length >= size) {
      out.push(current);
      current = "";
    }
  }
  if (current) out.push(current);
  return out;
}

const PAUSE = 250;
const TYPING = 35;
/** How often the cards of the requests are looked at again. */
const LOOK = 400;
const BOARD = "/api/v1/runs/board/stream";

export function demoEventSource(api: DemoApi) {
  return class DemoEventSource extends EventTarget {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 2;
    readonly CONNECTING = 0;
    readonly OPEN = 1;
    readonly CLOSED = 2;
    readyState = 0;
    readonly url: string;
    readonly withCredentials: boolean;
    onopen: ((e: Event) => void) | null = null;
    onmessage: ((e: MessageEvent) => void) | null = null;
    onerror: ((e: Event) => void) | null = null;
    private timers: ReturnType<typeof setTimeout>[] = [];

    constructor(url: string | URL, init?: EventSourceInit) {
      super();
      this.url = new URL(url, window.location.href).href;
      this.withCredentials = init?.withCredentials ?? false;
      this.timers.push(setTimeout(() => this.play(), 0));
    }

    private fire(e: Event) {
      this.dispatchEvent(e);
      if (e.type === "open") this.onopen?.(e);
      else if (e.type === "error") this.onerror?.(e);
      else if (e.type === "message") this.onmessage?.(e as MessageEvent);
    }

    private later(delay: number, f: () => void) {
      this.timers.push(setTimeout(() => this.readyState !== 2 && f(), delay));
    }

    /** The cards, at first and each time one changes. */
    private follow(told = "") {
      const now = JSON.stringify(api.cards());
      if (now !== told) this.fire(new MessageEvent("board", { data: now }));
      this.later(LOOK, () => this.follow(now));
    }

    private play() {
      if (new URL(this.url).pathname === BOARD) {
        this.readyState = 1;
        this.fire(new Event("open"));
        this.follow();
        return;
      }
      const text = api.stream(new URL(this.url));
      if (text === null) {
        this.readyState = 2;
        this.fire(new Event("error"));
        return;
      }
      this.readyState = 1;
      this.fire(new Event("open"));
      let at = 0;
      let past = api.happened(new URL(this.url));
      for (const b of blocks(text)) {
        // Typed below from the whole message, in its language.
        if (b.type === "message.delta") continue;
        if (past-- > 0) {
          this.later(0, () => this.fire(new MessageEvent(b.type, { data: b.data, lastEventId: b.id })));
          continue;
        }
        if (b.type === "message.created") {
          const content = (JSON.parse(b.data) as { payload?: { role?: string; content?: string } }).payload;
          if (content?.role !== "user" && content?.content) {
            for (const piece of pieces(content.content)) {
              at += TYPING;
              this.later(at, () =>
                this.fire(new MessageEvent("message.delta", { data: JSON.stringify({ text: piece }) })),
              );
            }
          }
        }
        at += PAUSE;
        this.later(at, () => this.fire(new MessageEvent(b.type, { data: b.data, lastEventId: b.id })));
      }
    }

    close() {
      this.readyState = 2;
      for (const t of this.timers) clearTimeout(t);
      this.timers = [];
    }
  };
}
