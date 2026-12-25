import { useSyncExternalStore } from "react";
import { PICTURED } from "./layouts";

/** How the arrangements of the home screen are shown, in this browser: as they are, or drawn. */
export type Look = "pictures" | "drawings";

const KEY = "bragnan.layouts.look";
const listeners = new Set<() => void>();
/** Where nothing can be kept, the choice lasts until the page is left. */
let chosen: Look | null = null;

function read(): Look {
  if (chosen) return chosen;
  try {
    return localStorage.getItem(KEY) === "drawings" ? "drawings" : "pictures";
  } catch {
    return "pictures";
  }
}

export function setLook(look: Look) {
  chosen = look;
  try {
    localStorage.setItem(KEY, look);
  } catch {
    /* storage unavailable */
  }
  for (const l of listeners) l();
}

/** Drawn whatever was chosen in a version of the app that has no picture: there is nothing to choose there. */
export function useLook(): { look: Look; choice: boolean } {
  const look = useSyncExternalStore<Look>(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => "pictures",
  );
  const choice = PICTURED.size > 0;
  return { look: choice ? look : "drawings", choice };
}
