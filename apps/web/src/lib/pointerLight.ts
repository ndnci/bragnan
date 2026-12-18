import { useSyncExternalStore } from "react";

/** The pointer in our colours and its light: on unless turned off on this device. */
const KEY = "bragnan.pointer";
const listeners = new Set<() => void>();

function read(): boolean {
  try {
    return localStorage.getItem(KEY) !== "system";
  } catch {
    return true;
  }
}

export function setPointerLight(on: boolean) {
  try {
    localStorage.setItem(KEY, on ? "light" : "system");
  } catch {
    /* storage unavailable: the choice lasts until the page is left */
  }
  for (const l of listeners) l();
}

export function usePointerLight(): boolean {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => false,
  );
}

/**
 * Our pointer's images, under the path the app is served from: the demo lives under `/demo`, and a
 * CSS `url("/cursors/…")` would look for them at the site's root.
 */
export function cursorImages(base: string): Record<"--cursor-arrow" | "--cursor-hand", string> {
  return {
    "--cursor-arrow": `url("${base}/cursors/arrow.svg") 5 3, default`,
    "--cursor-hand": `url("${base}/cursors/hand.svg") 11 4, pointer`,
  };
}
