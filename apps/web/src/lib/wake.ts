"use client";

/**
 * Whether this device listens for the phrase that wakes Bragnan (ADR-0146), and what it is doing about it.
 * The phrase belongs to the person, on the server; listening belongs to the device, and stays here.
 */
import { create } from "zustand";

export type WakeState =
  /** Not listening: not chosen here, not allowed, or nobody signed in. */
  | "off"
  /** The engine is being loaded, or the browser asks for the microphone. */
  | "starting"
  | "watching"
  /** Held for a moment: somebody speaks to Bragnan already, or it speaks. */
  | "resting"
  /** Stopped by the person, until they start it again or open the app again. */
  | "paused"
  /** Another tab of this browser listens already. */
  | "elsewhere"
  | "trouble";

export type WakeTrouble = "denied" | "unavailable" | "unsupported" | "failed";

interface Wake {
  state: WakeState;
  trouble: WakeTrouble | null;
  /** The devices's own choice, for the person signed in. */
  chosen: boolean;
  paused: boolean;
  /** The phrase is being chosen: that window has the microphone. */
  choosing: boolean;
  /** Counts the times somebody asked to try again. */
  attempt: number;
  set: (part: Partial<Pick<Wake, "state" | "trouble" | "paused" | "choosing">>) => void;
  again: () => void;
}

export const useWake = create<Wake>((set) => ({
  state: "off",
  trouble: null,
  chosen: false,
  paused: false,
  choosing: false,
  attempt: 0,
  set,
  again: () => set((s) => ({ attempt: s.attempt + 1, trouble: null, paused: false })),
}));

const key = (user: string) => `bragnan-wake-${user}`;

/** Reads what this device was told, for this person. */
export function readChosen(user: string) {
  let chosen = false;
  try {
    chosen = localStorage.getItem(key(user)) === "on";
  } catch {
    // A browser that keeps nothing: it is asked again next time.
  }
  useWake.setState({ chosen });
}

export function choose(user: string, chosen: boolean) {
  try {
    if (chosen) localStorage.setItem(key(user), "on");
    else localStorage.removeItem(key(user));
  } catch {
    // Kept until the page is left.
  }
  useWake.setState((s) => ({ chosen, paused: false, trouble: null, attempt: s.attempt + 1 }));
}

/** How long to wait before trying again after a failure; `null`: no more, the person decides. */
export function nextTry(failures: number): number | null {
  return [2_000, 10_000, 60_000][failures - 1] ?? null;
}
