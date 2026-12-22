/** What is chosen on this phone and for it alone: it says nothing of the person, only of the screen. */
import { useSyncExternalStore } from "react";
import { secureStore } from "./secure";

const DEFAULTS = {
  /** The names of the tabs under their icons. */
  tabNames: false,
  /** The first visit was shown around. */
  shownAround: false,
};
type Choices = typeof DEFAULTS;

const KEY = "bragnan.phone";
let choices: Choices | null = null;
const listeners = new Set<() => void>();
const tell = () => listeners.forEach((l) => l());

const loading = secureStore
  .get(KEY)
  .then((kept) => ({ ...DEFAULTS, ...(kept ? (JSON.parse(kept) as Partial<Choices>) : {}) }))
  .catch(() => DEFAULTS)
  .then((c) => {
    choices ??= c;
    tell();
  });

export async function choose(change: Partial<Choices>) {
  await loading;
  choices = { ...DEFAULTS, ...choices, ...change };
  tell();
  // Not kept (a full phone): it lasts until the app is closed.
  await secureStore.set(KEY, JSON.stringify(choices)).catch(() => undefined);
}

/** Null until the phone has read them, an instant after the app opens. */
export function useChoices(): Choices | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => choices,
  );
}
