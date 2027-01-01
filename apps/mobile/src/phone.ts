/** What is chosen on this phone and for it alone: it says nothing of the person, only of the screen. */
import { useSyncExternalStore } from "react";
import { secureStore } from "./secure";

const DEFAULTS = {
  /** The names of the tabs under their icons. */
  tabNames: false,
  /** The arrangements of the home screen are shown as they are, or drawn. */
  layoutLook: "pictures" as "pictures" | "drawings",
  /** The colour of the last person of this phone: what it opens in, before their instance answers. */
  accent: "",
  /** The instances where a page opens first (ADR-0260): the app waits for them to say which one before it shows a screen. */
  firstPages: [] as string[],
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
  /** The instances this phone sends its health data to (ADR-0217), and when it last did. */
  health: [] as string[],
  healthSent: {} as Record<string, string>,
  /** The titles of tasks are on the widgets, where anyone who sees the phone reads them (ADR-0220). */
  widgetTitles: false,
  /** The timers of pages (ADR-0260), by widget: when one that runs is over, or the seconds that stay of one that is held. */
  timers: {} as Record<string, { ends?: number; left?: number }>,
  /** The folder that was left last in a widget of a page (ADR-0276); "" is all of the files. */
  folders: {} as Record<string, string>,
  /** The kinds of the widgets of the pages opened last, in the order they are read: what is drawn while one is read again. */
  shapes: {} as Record<string, string[]>,
};
export type Choices = typeof DEFAULTS;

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

/** Starts, holds or forgets a timer. Few are kept, as for the notes. */
export async function setTimer(id: string, state: Choices["timers"][string] | null) {
  await loading;
  const others = Object.entries((choices ?? DEFAULTS).timers).filter(([one]) => one !== id);
  await choose({ timers: Object.fromEntries([...others, ...(state ? [[id, state]] : [])].slice(-20)) });
}

/** The folder a widget comes back to. Few are kept, as for the notes. */
export async function keepFolder(id: string, folder: string) {
  await loading;
  const others = Object.entries((choices ?? DEFAULTS).folders).filter(([one]) => one !== id);
  await choose({ folders: Object.fromEntries([...others, [id, folder]].slice(-10)) });
}

/** The kinds of the widgets of a page. Few pages are kept, and nothing is written when nothing changed. */
export async function keepShape(id: string, kinds: string[]) {
  await loading;
  const { shapes } = choices ?? DEFAULTS;
  if (shapes[id]?.join(" ") === kinds.join(" ")) return;
  const others = Object.entries(shapes).filter(([one]) => one !== id);
  await choose({ shapes: Object.fromEntries([...others, [id, kinds.slice(0, 40)]].slice(-6)) });
}

/** A page opens first on this instance, or no longer does. */
export async function keepFirstPage(instance: string, opens: boolean) {
  await loading;
  const others = (choices ?? DEFAULTS).firstPages.filter((id) => id !== instance);
  await choose({ firstPages: opens ? [...others, instance] : others });
}

/** The instance is forgotten: this phone listens for nothing of it. */
export async function stopWaking(instance: string) {
  await loading;
  const { wakes } = choices ?? DEFAULTS;
  if (wakes.includes(instance)) await choose({ wakes: wakes.filter((id) => id !== instance) });
}

/** The instance is forgotten: this phone sends it no health data any more. */
export async function stopHealth(instance: string) {
  await loading;
  const { health, healthSent } = choices ?? DEFAULTS;
  if (!health.includes(instance) && !(instance in healthSent)) return;
  await choose({
    health: health.filter((id) => id !== instance),
    healthSent: Object.fromEntries(Object.entries(healthSent).filter(([id]) => id !== instance)),
  });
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
