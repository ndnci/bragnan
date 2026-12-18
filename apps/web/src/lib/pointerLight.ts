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
