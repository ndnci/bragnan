import { useSyncExternalStore } from "react";
import { POINTER_KEY as KEY } from "./pointer";

/** The pointer in our colours and its light: on unless turned off on this device. */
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
  if (typeof document !== "undefined") document.documentElement.dataset.pointer = on ? "light" : "system";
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
