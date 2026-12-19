// Writing the address bar (ADR-0081). Addresses change through the History API, which Next.js
// follows: the presence screen stays in place, so the sphere, a reply being written and the
// composer are untouched, and no page is asked to the server again.

import { pathOf, type Route } from "./routes";

/** The screen this one was opened from, and how many steps of the history lie between them. */
export interface Trail {
  from: string;
  steps: number;
}

export const BASE = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
/** The static demo is files: each page is a folder, and an address in it ends with a slash. */
export const DEMO = process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1";
/** Where the trail is kept in a history entry: it survives a reload. */
const STATE = "bragnanTrail";

/** The address of one of the app's paths, under the path the app is served from. */
export function hrefOf(path: string, base = BASE, demo = DEMO): string {
  const [pathname = "/", query] = path.split("?");
  const folder = demo && !pathname.endsWith("/") ? `${pathname}/` : pathname;
  return `${base}${folder}${query ? `?${query}` : ""}`;
}

/** Where the trail leads after going from `from` to `to`. */
export function nextTrail(from: Route, to: Route, trail: Trail | null, replace: boolean): Trail | null {
  // The presence screen is where everything starts: nothing to go back to from it, nor to it
  // (closing the window does it).
  if (to.panel === null || from.panel === null) return null;
  if (from.panel !== to.panel) {
    // Replaced, the screen left is no longer in the history: what it came from is.
    return replace ? trail : { from: pathOf(from), steps: 1 };
  }
  return trail && { from: trail.from, steps: trail.steps + (replace ? 0 : 1) };
}

/** Writes the address of `to`; returns its trail. */
export function written(from: Route, to: Route, trail: Trail | null, replace: boolean): Trail | null {
  const next = nextTrail(from, to, trail, replace);
  if (typeof window === "undefined") return next;
  const path = pathOf(to);
  if (path === pathOf(from)) return trail;
  const state = { [STATE]: next };
  if (replace) window.history.replaceState(state, "", hrefOf(path));
  else window.history.pushState(state, "", hrefOf(path));
  return next;
}

/** Goes back over the steps made since the screen was opened. */
export function leave(trail: Trail) {
  window.history.go(-trail.steps);
}

/** The trail of the history entry on screen. */
export function trailHere(): Trail | null {
  const kept = (window.history.state as Record<string, unknown> | null)?.[STATE] as Trail | null | undefined;
  return kept && typeof kept.from === "string" && Number.isInteger(kept.steps) && kept.steps > 0
    ? kept
    : null;
}

/** Gives the place on screen the one address it has: an old link or `/account` become it. */
export function tidy(route: Route) {
  const { pathname, search, hash } = window.location;
  const href = hrefOf(pathOf(route));
  if (href !== pathname + search) window.history.replaceState({ [STATE]: trailHere() }, "", href + hash);
}
