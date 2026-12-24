import { create } from "zustand";

/**
 * The notes beside an answer that were closed in this browser. A note leaves the screen for a moment each
 * time an approval takes its place, or the menu opens: what was closed must not come back with it.
 */
const KEY = "bragnan.notes.closed";
/** Old ones are of requests nobody opens any more. */
export const KEPT = 200;

function read(): string[] {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(kept) ? kept.filter((k) => typeof k === "string") : [];
  } catch {
    return [];
  }
}

export const useClosedNotes = create<{ closed: string[]; close: (note: string) => void }>((set) => ({
  closed: read(),
  close: (note) => {
    // Another tab may have closed some since.
    const closed = [...read().filter((k) => k !== note), note].slice(-KEPT);
    set((s) => ({ closed: [...new Set([...s.closed, ...closed])].slice(-KEPT) }));
    try {
      localStorage.setItem(KEY, JSON.stringify(closed));
    } catch {
      // No storage here: it stays closed as long as the page is open.
    }
  },
}));
