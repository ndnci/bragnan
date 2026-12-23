// Plays a recorded event stream at a reading pace. An answer arrives a few words at a time, as the
// real stream's `message.delta` events do. Those of the recording are left out: the whole message
// says the same, and may have been translated.

import type { DemoApi } from "./api";

export interface Played {
  /** Empty when the stream gives none. */
  id: string;
  type: string;
  data: string;
}

/** Splits an event stream into its events. */
export function blocks(text: string): Played[] {
  const out: Played[] = [];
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

/**
 * Tells the events of a stream one after the other, each in its time, until it is stopped with what
 * this answers; `null` when the demo has no such stream. Nothing is told before this returns.
 */
export function play(api: DemoApi, url: URL, tell: (event: Played) => void): (() => void) | null {
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const later = (delay: number, f: () => void) => {
    const timer = setTimeout(() => {
      timers.delete(timer);
      f();
    }, delay);
    timers.add(timer);
  };
  const stop = () => {
    timers.forEach(clearTimeout);
    timers.clear();
  };

  if (url.pathname === BOARD) {
    // The cards, at first and each time one changes. No end: it looks at what is in memory, while
    // somebody has the screen open.
    const follow = (told: string) => {
      const now = JSON.stringify(api.cards());
      later(LOOK, () => follow(now));
      if (now !== told) tell({ id: "", type: "board", data: now });
    };
    later(0, () => follow(""));
    return stop;
  }

  const text = api.stream(url);
  if (text === null) return null;
  let at = 0;
  let past = api.happened(url);
  for (const event of blocks(text)) {
    // Typed below from the whole message, in its language.
    if (event.type === "message.delta") continue;
    if (past-- > 0) {
      later(0, () => tell(event));
      continue;
    }
    if (event.type === "message.created") {
      const said = (JSON.parse(event.data) as { payload?: { role?: string; content?: string } }).payload;
      if (said?.role !== "user" && said?.content) {
        for (const piece of pieces(said.content)) {
          at += TYPING;
          later(at, () => tell({ id: "", type: "message.delta", data: JSON.stringify({ text: piece }) }));
        }
      }
    }
    at += PAUSE;
    later(at, () => tell(event));
  }
  return stop;
}
