// The address asked for before signing in at another service (single sign-on), whose answer only
// knows the home page. Kept in this tab, for the time of a sign-in, and used once.

import { afterSignIn } from "./routes";

const STORE = "bragnan.next";
const KEPT_MS = 15 * 60_000;

export function keepNext(next: string | null, now = Date.now()) {
  try {
    const path = afterSignIn(next);
    if (path === "/") sessionStorage.removeItem(STORE);
    else sessionStorage.setItem(STORE, JSON.stringify({ path, at: now }));
  } catch {
    // Storage is off: signing in opens the home page.
  }
}

/** The address to open now that the person is signed in, or null. */
export function takeNext(now = Date.now()): string | null {
  try {
    const kept = JSON.parse(sessionStorage.getItem(STORE) ?? "null") as { path?: string; at?: number } | null;
    sessionStorage.removeItem(STORE);
    if (!kept || typeof kept.at !== "number" || now - kept.at > KEPT_MS) return null;
    const path = afterSignIn(kept.path);
    return path === "/" ? null : path;
  } catch {
    return null;
  }
}
