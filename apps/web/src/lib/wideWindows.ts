import { useSyncExternalStore } from "react";

/** Whether the large windows take the whole screen: one choice for all of them, kept on this device. */
const KEY = "bragnan.wideWindows";
const listeners = new Set<() => void>();
/** When storage is unavailable, the choice lasts until the page is left. */
let unsaved = false;

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return unsaved;
  }
}

export function setWideWindows(on: boolean) {
  unsaved = on;
  try {
    if (on) localStorage.setItem(KEY, "on");
    else localStorage.removeItem(KEY);
  } catch {
    /* kept in `unsaved` */
  }
  for (const l of listeners) l();
}

export function useWideWindows(): boolean {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => false,
  );
}
