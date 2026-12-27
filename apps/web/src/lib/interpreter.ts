"use client";

// The interpreter (ADR-0201): what this device keeps of it. What is said in it is kept nowhere.

import { useCallback, useState } from "react";
import { pairFrom, type Pair } from "@bragnan/client/interpreter";

const KEY = "bragnan.interpreter";

export interface InterpreterChoices {
  pair: Pair;
  /** What is interpreted is read aloud. */
  aloud: boolean;
  /** Once it was read, the other person is listened to. */
  turns: boolean;
  /** On a phone, the other person's side is turned round. */
  across: boolean;
}

/** Only on the client: the window that uses it is made there. */
function kept(mine: string): InterpreterChoices {
  let saved: Partial<Record<keyof InterpreterChoices, unknown>> = {};
  try {
    saved = (JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {}) as typeof saved;
  } catch {
    /* what is not read is chosen again */
  }
  return {
    pair: pairFrom(saved.pair, mine),
    aloud: saved.aloud !== false,
    turns: saved.turns === true,
    across: saved.across !== false,
  };
}

/** The languages and the ways of the last time on this device. */
export function useInterpreterChoices(mine: string) {
  const [choices, setChoices] = useState(() => kept(mine));
  const choose = useCallback((change: Partial<InterpreterChoices>) => {
    setChoices((before) => {
      const after = { ...before, ...change };
      try {
        localStorage.setItem(KEY, JSON.stringify(after));
      } catch {
        /* it lasts until the window is closed */
      }
      return after;
    });
  }, []);
  return [choices, choose] as const;
}
