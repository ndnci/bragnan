import { useSyncExternalStore } from "react";

/** Whether maps open on their streets on this device: the person said yes once, knowing what it tells (ADR-0280). */
const KEY = "bragnan.map.streets";
const listeners = new Set<() => void>();
let kept: boolean | undefined;

function read(): boolean {
  try {
    kept ??= localStorage.getItem(KEY) === "1";
  } catch {
    kept = false;
  }
  return kept;
}
function want(on: boolean) {
  kept = on;
  try {
    if (on) localStorage.setItem(KEY, "1");
    else localStorage.removeItem(KEY);
  } catch {
    /* storage unavailable: until the page is left */
  }
  listeners.forEach((l) => l());
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const useStreets = () => [useSyncExternalStore(subscribe, read, () => false), want] as const;
