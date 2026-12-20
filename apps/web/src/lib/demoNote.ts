/**
 * The demo's note starts as a round button where it would be in the way: in a frame of another site
 * (its own page already says what the demo is) and on a small screen. Opened or made small, it stays
 * so for as long as the tab is open.
 */
const KEPT = "bragnan-demo-note";
const SMALL_SCREEN = "(max-width: 640px)";

type Place = Pick<Window, "self" | "top" | "matchMedia" | "sessionStorage">;

export function startsSmall(w: Place = window): boolean {
  const kept = w.sessionStorage.getItem(KEPT);
  if (kept) return kept === "small";
  return w.self !== w.top || w.matchMedia(SMALL_SCREEN).matches;
}

export function keepNote(small: boolean, w: Place = window) {
  w.sessionStorage.setItem(KEPT, small ? "small" : "open");
}
