"use client";

// Where the person is in a thread: what is on screen stays where it is while what is around it is read or grows,
// and is found again when the page is loaded again.

/** Where a thread is: this exchange, so far under the top of what is seen. */
export interface Place {
  run: string;
  offset: number;
}

const STORE = "bragnan.thread";
/** Threads whose place is remembered; the ones left the longest ago go first. */
const KEPT = 40;

let known: Map<string, Place> | undefined;
let saving: ReturnType<typeof setTimeout> | undefined;

function places(): Map<string, Place> {
  if (known) return known;
  known = new Map();
  try {
    const kept = JSON.parse(sessionStorage.getItem(STORE) ?? "[]") as unknown;
    if (Array.isArray(kept))
      for (const [id, place] of kept as [string, Partial<Place> | null][])
        if (typeof place?.run === "string" && typeof place.offset === "number")
          known.set(id, { run: place.run, offset: place.offset });
  } catch {
    // Storage is off or unreadable: remembered until the page is left.
  }
  return known;
}

/** Where the person was with this request on screen. */
export const placeOf = (runId: string): Place | null => places().get(runId) ?? null;

export function keepPlace(runId: string, { run, offset }: Place) {
  const all = places();
  all.delete(runId);
  all.set(runId, { run, offset: Math.round(offset) });
  for (const oldest of all.keys()) {
    if (all.size <= KEPT) break;
    all.delete(oldest);
  }
  clearTimeout(saving);
  saving = setTimeout(() => {
    try {
      sessionStorage.setItem(STORE, JSON.stringify([...all]));
    } catch {
      // Same: this tab remembers until it is loaded again.
    }
  }, 200);
}

/** Forgets every place: another person may sign in on this tab. */
export function forgetPlaces() {
  clearTimeout(saving);
  known = new Map();
  try {
    sessionStorage.removeItem(STORE);
  } catch {
    // Nothing was kept.
  }
}

/** What a place is measured on: where each exchange starts and ends, from the top of what is seen. */
export interface Edge {
  run: string;
  top: number;
  bottom: number;
}

/**
 * The exchange that stays still while the others change: the first one that starts on screen, whose top nothing
 * above it moves, or the one that fills the screen.
 */
export function stillOne(edges: readonly Edge[], high: number): Place | null {
  const starts = edges.find((e) => e.top >= 0 && e.top < high);
  const fills = edges.find((e) => e.top < 0 && e.bottom > 0);
  const one = starts ?? fills;
  return one ? { run: one.run, offset: one.top } : null;
}
