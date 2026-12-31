"use client";

import { useSyncExternalStore } from "react";
import { create } from "zustand";
import { LOOK, lookFrom, type Item, type Look } from "./logic";

const KEY = "bragnan.files.look";
const listeners = new Set<() => void>();
/** Read once; where nothing can be kept, the choice lasts until the page is left. */
let look: Look | null = null;

function read(): Look {
  if (look) return look;
  try {
    look = lookFrom(JSON.parse(localStorage.getItem(KEY) ?? "null"));
  } catch {
    look = LOOK;
  }
  return look;
}

export function changeLook(change: Partial<Look>) {
  look = { ...read(), ...change };
  try {
    localStorage.setItem(KEY, JSON.stringify(look));
  } catch {
    /* storage unavailable */
  }
  for (const l of listeners) l();
}

/** How this device shows files, the same in every explorer open on it. */
export function useLook(): Look {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => LOOK,
  );
}

/** Files and folders taken with Ctrl + C or Ctrl + X, for every explorer of this page. */
interface Clipboard {
  taken: { how: "copy" | "move"; items: Item[] } | null;
  take: (how: "copy" | "move", items: Item[]) => void;
  clear: () => void;
}

export const useClipboard = create<Clipboard>((set) => ({
  taken: null,
  take: (how, items) => set({ taken: { how, items } }),
  clear: () => set({ taken: null }),
}));

/** What is being dragged: the browser tells its content only once it is dropped. */
export const dragged: { items: Item[] } = { items: [] };
