/** The guide of the first visit: what it points at, where that is, and how far it went. */
import { createRef, useSyncExternalStore, type RefObject } from "react";
import type { HostInstance } from "react-native";
import { choose } from "@/phone";

export const STEPS = ["sphere", "composer", "inbox", "tabs"] as const;
export type Step = (typeof STEPS)[number];

/** The real controls, which say where they are. */
export const places: Record<Step, RefObject<HostInstance | null>> = {
  sphere: createRef(),
  composer: createRef(),
  inbox: createRef(),
  tabs: createRef(),
};

/** Those that are on screen: some arrangements of the home screen have no sphere. */
export const stepsHere = () => STEPS.filter((step) => step !== "sphere" || places.sphere.current !== null);

let at: number | null = null;
const listeners = new Set<() => void>();

/** Goes to a step. Past the last one, or with null, it is over and does not come back by itself. */
export function goGuide(to: number | null) {
  at = to !== null && to >= 0 && to < stepsHere().length ? to : null;
  if (at === null) void choose({ shownAround: true });
  listeners.forEach((l) => l());
}

export function useGuide(): number | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => at,
  );
}
