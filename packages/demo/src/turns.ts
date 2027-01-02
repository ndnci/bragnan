// What a press on a widget of turns does, as the server does it (`crates/core/src/turns.rs`): `contracts/turns.json` holds the
// same cases. What is shown afterwards is worked out by the widget itself (`packages/client/src/turns.ts`).

import type { TileConfig } from "@bragnan/client/pages";
import { rhythmOf, taking, turnNow, type Turn } from "@bragnan/client/turns";

/** The turns once it is done, passed, or exchanged with somebody; nothing when that cannot be. */
export function turnAfter(config: TileConfig, act: string, today: string, other?: string): Turn | undefined {
  const people = taking(config).map((p) => p.id ?? p.text);
  const turn = config.turn;
  if (!turn || people.length < 2) return undefined;
  const now = numberOf(config, today);
  const first = Math.max(0, people.indexOf(turn.first ?? ""));
  const usual = (n: number, from = first) => people[(from + n) % people.length]!;
  const who = (n: number) => turn.swaps?.find((s) => s.n === n && people.includes(s.who))?.who ?? usual(n);
  /** An exchange that changes nothing, or that is behind, is not kept. */
  const tidy = ({ swaps, ...rest }: Turn, from: number, begins = first): Turn => {
    const kept = (swaps ?? [])
      .filter((s) => s.n >= from && people.includes(s.who) && usual(s.n, begins) !== s.who)
      .sort((a, b) => a.n - b.n);
    return kept.length ? { ...rest, swaps: kept } : rest;
  };
  if (act === "done") {
    if (rhythmOf(config) !== "done") return undefined;
    return tidy({ ...turn, count: now + 1, done: today }, now + 1);
  }
  if (act === "skip") {
    const begins = (first + 1) % people.length;
    const swaps = turn.swaps?.filter((s) => s.n > now).map((s) => ({ ...s, n: s.n - 1 }));
    return tidy({ ...turn, first: people[begins], swaps }, now, begins);
  }
  if (act !== "swap" || !other || !people.includes(other) || other === who(now)) return undefined;
  const last = Math.max(now, ...(turn.swaps ?? []).map((s) => s.n)) + people.length;
  let theirs = now + 1;
  while (theirs <= last && who(theirs) !== other) theirs++;
  const swaps = (turn.swaps ?? []).filter((s) => s.n !== now && s.n !== theirs);
  swaps.push({ n: now, who: other });
  if (theirs <= last) swaps.push({ n: theirs, who: who(now) });
  return tidy({ ...turn, swaps }, now);
}

/** The number of the turn of that day: how many began since the first one. */
function numberOf(config: TileConfig, today: string): number {
  if (rhythmOf(config) === "done") return config.turn?.count ?? 0;
  const since = turnNow(config, today)?.since ?? today;
  let n = 0;
  // Each turn says when the one after begins.
  for (let day = config.turn!.from; day < since; n++) {
    const until = turnNow(config, day)?.until;
    if (!until || until <= day) break;
    day = until;
  }
  return n;
}
