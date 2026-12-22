"use client";

// Where each page was scrolled to, kept in this tab of the browser: going back to a page resumes
// where it was, and a page never opened before starts at the top. A panel shows one page at a time
// in the same scrolling box (its sections, tabs and details), so the box cannot remember by itself.

import { useCallback, useLayoutEffect, type RefCallback } from "react";
import { create } from "zustand";

const STORE = "bragnan.scroll";
/** Pages remembered; the ones left the longest ago go first. */
const KEPT = 200;
/** How long a page that is still loading is followed to the place it was left at. */
const PATIENCE = 5_000;
/** How long it is held there: what loads above moves it in its first moments. */
const SETTLING = 600;
const BY_HAND = ["wheel", "touchstart", "pointerdown", "keydown"] as const;

let positions: Map<string, number> | undefined;
let saving: ReturnType<typeof setTimeout> | undefined;

function known(): Map<string, number> {
  if (positions) return positions;
  positions = new Map();
  try {
    const kept = JSON.parse(sessionStorage.getItem(STORE) ?? "[]") as unknown;
    if (Array.isArray(kept)) {
      for (const pair of kept as unknown[]) {
        if (Array.isArray(pair) && typeof pair[0] === "string" && typeof pair[1] === "number") {
          positions.set(pair[0], pair[1]);
        }
      }
    }
  } catch {
    // Storage is off or unreadable: remembered until the page is left.
  }
  return positions;
}

export function positionOf(place: string): number {
  return known().get(place) ?? 0;
}

export function keepPosition(place: string, top: number) {
  const all = known();
  all.delete(place);
  if (top > 0) all.set(place, Math.round(top));
  for (const oldest of all.keys()) {
    if (all.size <= KEPT) break;
    all.delete(oldest);
  }
  clearTimeout(saving);
  saving = setTimeout(() => {
    try {
      sessionStorage.setItem(STORE, JSON.stringify([...all]));
    } catch {
      // Same: this tab remembers until it is closed or reloaded.
    }
  }, 200);
}

/** Forgets every position: another person may sign in on this tab. */
export function forgetPositions() {
  clearTimeout(saving);
  positions = new Map();
  try {
    sessionStorage.removeItem(STORE);
  } catch {
    // Nothing was kept.
  }
}

/**
 * Puts a scrolling box where this place was left, then follows it. Returns what stops following.
 * `resume` is off while something else moves the box (the guide, to what it shows).
 */
export function follow(box: HTMLElement, place: string, resume = true): () => void {
  const wanted = positionOf(place);
  const start = performance.now();
  let reached = 0;
  let frame = 0;
  // Its content may load after it opens: until the box is tall enough, then until it stops moving.
  const put = () => {
    frame = 0;
    if (Math.abs(box.scrollTop - wanted) > 1) box.scrollTop = wanted;
    const now = performance.now();
    if (reached === 0 && box.scrollTop >= wanted - 1) reached = now;
    if (now < (reached === 0 ? start + PATIENCE : reached + SETTLING)) frame = requestAnimationFrame(put);
  };
  if (resume) {
    if (wanted > 0) put();
    else box.scrollTop = 0;
  }
  const letGo = () => {
    cancelAnimationFrame(frame);
    frame = 0;
  };
  const onScroll = () => {
    if (frame === 0) keepPosition(place, box.scrollTop);
  };
  box.addEventListener("scroll", onScroll, { passive: true });
  for (const type of BY_HAND) box.addEventListener(type, letGo, { passive: true });
  return () => {
    letGo();
    box.removeEventListener("scroll", onScroll);
    for (const type of BY_HAND) box.removeEventListener(type, letGo);
  };
}

/** For a scrolling box of its own (a long list beside a detail): a ref that remembers its place. */
export function useScrollMemory<T extends HTMLElement>(place: string): RefCallback<T> {
  return useCallback((box: T | null) => (box ? follow(box, place) : undefined), [place]);
}

/** The box that scrolls around an element. */
export function boxAround(el: HTMLElement): HTMLElement | null {
  for (let at = el.parentElement; at; at = at.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(at).overflowY)) return at;
  }
  return null;
}

/** For a page shown in a scrolling box it does not draw: a ref for any element inside it. */
export function useScrollMemoryAround<T extends HTMLElement>(place: string, resume = true): RefCallback<T> {
  return useCallback(
    (el: T | null) => {
      const box = el && boxAround(el);
      return box ? follow(box, place, resume) : undefined;
    },
    [place, resume],
  );
}

/** The page shown in the open panel, from the widest part to the narrowest. */
const useParts = create<{ parts: Partial<Record<1 | 2, string>> }>(() => ({ parts: {} }));

/**
 * Says which page a panel shows: its section or tab (1), and what is open inside it (2). Every
 * view of a panel that takes the place of another says so, or it opens scrolled like the last one.
 */
export function usePanelPage(level: 1 | 2, name: string) {
  useLayoutEffect(() => {
    useParts.setState(({ parts }) => ({ parts: { ...parts, [level]: name } }));
    return () =>
      useParts.setState(({ parts }) => {
        // The next view may have said its own name already.
        if (parts[level] !== name) return { parts };
        const { [level]: _, ...rest } = parts;
        return { parts: rest };
      });
  }, [level, name]);
}

/** The page the open panel shows: `account/notifications`. */
export function usePanelPlace(panel: string): string {
  return useParts(({ parts }) => [panel, parts[1], parts[2]].filter(Boolean).join("/"));
}
