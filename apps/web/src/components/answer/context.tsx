"use client";

import type { Scope } from "@bragnan/client/formula";
import { fillIn, writeNumber, type Measure } from "@bragnan/client/measure";
import { useLocale } from "next-intl";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";

interface Answer {
  /** What the sliders and fields of this answer are at, by the name formulas call them. */
  scope: Scope;
  set: (name: string, value: number) => void;
  /** Sends the next message of this conversation; absent where an answer is only read. */
  ask?: (text: string) => void;
  asking: boolean;
  /** The request it answers, or the app it is the page of (`appPlace`): what is ticked in it is kept under
   *  this name, in this browser. */
  id: string;
  /** The answer is whole and kept: the server knows what it holds. */
  written: boolean;
}

const AnswerContext = createContext<Answer>({
  scope: {},
  set: () => undefined,
  asking: false,
  id: "",
  written: false,
});
export const useAnswer = () => useContext(AnswerContext);

/**
 * The view around, as the answer holds it: a button that sends to an API names it, and the server finds
 * there what it sends (ADR-0138). `readAt`: when what a live view shows was read.
 */
export const WrittenAs = createContext<{ name: string; body: string; readAt: string | null } | null>(null);

/** What the parts of one answer share: a slider changes the formulas of all of them. */
export function AnswerValues({
  id,
  ask,
  asking,
  written,
  children,
}: {
  id: string;
  ask?: (text: string) => void;
  asking: boolean;
  written: boolean;
  children: ReactNode;
}) {
  const [scope, setScope] = useState<Scope>({});
  const set = useCallback(
    (name: string, value: number) => setScope((s) => (s[name] === value ? s : { ...s, [name]: value })),
    [],
  );
  const answer = useMemo(
    () => ({ scope, set, ask, asking, id, written }),
    [scope, set, ask, asking, id, written],
  );
  return <AnswerContext.Provider value={answer}>{children}</AnswerContext.Provider>;
}

/** A number in the person's language, with its unit. */
export function useWrite() {
  const locale = useLocale();
  return useCallback((n: number, measure: Measure = {}) => writeNumber(n, measure, locale), [locale]);
}

/** Text with its formulas (`{= price * people}`), worth what the values of now make them. */
export function Filled({ text }: { text: string }) {
  const { scope } = useAnswer();
  const write = useWrite();
  return fillIn(text, scope, write);
}
