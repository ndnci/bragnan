/** What is chosen on this phone and for it alone: it says nothing of the person, only of the screen. */
import { useSyncExternalStore } from "react";
import { secureStore } from "./secure";

const DEFAULTS = {
  /** The names of the tabs under their icons. */
  tabNames: false,
  /** The arrangements of the home screen are shown as they are, or drawn. */
  layoutLook: "pictures" as "pictures" | "drawings",
  /** The first visit was shown around. */
  shownAround: false,
  /** The requests whose note about their topic was closed, the last ones. */
  closedNotes: [] as string[],
  /** The languages and the ways of the interpreter (ADR-0201), the last time. */
  interpreter: null as {
    pair: readonly [string, string];
    aloud: boolean;
    turns: boolean;
    across: boolean;
  } | null,
  /** The instances whose phrase this phone listens for (ADR-0146). */
  wakes: [] as string[],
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

/** Few are kept: the keychain holds small things, and older requests are hardly opened again. */
export async function closeNote(runId: string) {
  await loading;
  const closed = (choices ?? DEFAULTS).closedNotes.filter((id) => id !== runId);
  await choose({ closedNotes: [...closed, runId].slice(-20) });
}

/** The instance is forgotten: this phone listens for nothing of it. */
export async function stopWaking(instance: string) {
  await loading;
  const { wakes } = choices ?? DEFAULTS;
  if (wakes.includes(instance)) await choose({ wakes: wakes.filter((id) => id !== instance) });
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
