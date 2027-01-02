// Plays a recorded event stream at a reading pace. An answer arrives a few words at a time, as the
// real stream's `message.delta` events do, and so does what is thought or said on the way. The pieces of the
// recording are left out: the whole text says the same, and may have been translated.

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

/** The text of an event that comes word after word before it, and as what; nothing for the others. */
function typedAs(event: Played): { type: string; text: string } | null {
  if (event.type !== "message.created" && event.type !== "run.aloud") return null;
  const { payload } = JSON.parse(event.data) as {
    payload?: { role?: string; content?: string; kind?: string; text?: string };
  };
  if (event.type === "run.aloud")
    return payload?.text
      ? { type: payload.kind === "thought" ? "thought.delta" : "message.delta", text: payload.text }
      : null;
  return payload?.role !== "user" && payload?.content
    ? { type: "message.delta", text: payload.content }
    : null;
}

const PAUSE = 250;
const TYPING = 35;

/** Each event with the pieces typed before it, and when these begin and it comes, from the beginning. */
function timed(events: Played[]) {
  let at = 0;
  return events.map((event) => {
    const from = at;
    const whole = typedAs(event);
    const typed = whole ? pieces(whole.text).map((text) => ({ type: whole.type, text })) : [];
    at += typed.length * TYPING + PAUSE;
    return { event, typed, from, at };
  });
}

const recordedAt = (event: Played): number =>
  Date.parse(String((JSON.parse(event.data) as { created_at?: unknown }).created_at)) || 0;

/** The event at the time it is played: a clock counts from it. */
function datedAt(event: Played, time: number): Played {
  const data = JSON.parse(event.data) as { created_at?: unknown };
  if (typeof data.created_at !== "string") return event;
  return { ...event, data: JSON.stringify({ ...data, created_at: new Date(time).toISOString() }) };
}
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
    // The conversations of the shared space are read again when one changes, as the server says it (ADR-0189).
    const follow = (told: string, heard: string, read: string) => {
      const now = JSON.stringify(api.cards());
      const said = api.said();
      const wrote = api.wrote();
      later(LOOK, () => follow(now, said, wrote));
      if (now !== told) tell({ id: "", type: "board", data: now });
      if (said !== heard) tell({ id: "", type: "changed", data: JSON.stringify({ threads: [] }) });
      if (wrote !== read) tell({ id: "", type: "changed", data: JSON.stringify({ automations: [] }) });
    };
    later(0, () => follow("", api.said(), api.wrote()));
    return stop;
  }

  const text = api.stream(url);
  if (text === null) return null;
  // What is typed comes from the whole message, in its language.
  const events = timed(
    blocks(text).filter((event) => event.type !== "message.delta" && event.type !== "thought.delta"),
  );
  const past = Math.min(api.happened(url), events.length);
  /** How long what already happened took. */
  const before = events[past - 1]?.at ?? 0;
  const over = past > 0 && past === events.length;
  const start = (over && recordedAt(events[0]!.event)) || Date.now() - before;
  events.forEach(({ event, typed, from, at }, i) => {
    const dated = datedAt(event, start + at);
    if (i < past) return later(0, () => tell(dated));
    typed.forEach(({ type, text }, piece) =>
      later(from + (piece + 1) * TYPING - before, () =>
        tell({ id: "", type, data: JSON.stringify({ text }) }),
      ),
    );
    later(at - before, () => tell(dated));
  });
  return stop;
}
