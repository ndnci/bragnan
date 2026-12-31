"use client";

import type { Scope } from "@bragnan/client/formula";
import type { RequestOptions } from "@bragnan/client/requestLimits";
import { fillIn, writeNumber, type Measure } from "@bragnan/client/measure";
import { useLocale } from "next-intl";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";

/** Sends the next message of the conversation, with what it is given besides its words. */
export type Ask = (text: string, given?: Partial<RequestOptions>) => void;

interface Answer {
  /** What the sliders and fields of this answer are at, by the name formulas call them. */
  scope: Scope;
  set: (name: string, value: number) => void;
  /** Those that come from the page around (ADR-0285): a control never puts its first value in the place of theirs. */
  given: Scope;
  /** Sends the next message of this conversation; absent where an answer is only read. */
  ask?: Ask;
  asking: boolean;
  /** The request it answers, or the app it is the page of (`appPlace`): what is ticked in it is kept under
   *  this name, in this browser. */
  id: string;
  /** The answer is whole and kept: the server knows what it holds. */
  written: boolean;
  /** Something else was asked after it, or it is the page of an app: nothing more is proposed. */
  over?: boolean;
}

const NOTHING: Scope = {};

const AnswerContext = createContext<Answer>({
  scope: {},
  set: () => undefined,
  given: {},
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
  over = false,
  given = NOTHING,
  onGiven,
  children,
}: {
  id: string;
  ask?: Ask;
  asking: boolean;
  written: boolean;
  over?: boolean;
  /** Data of the page that its formulas follow, and what a control of the same name changes there. */
  given?: Scope;
  onGiven?: (name: string, value: number) => void;
  children: ReactNode;
}) {
  const [own, setOwn] = useState<Scope>({});
  const scope = useMemo(() => ({ ...own, ...given }), [own, given]);
  const set = useCallback(
    (name: string, value: number) =>
      name in given
        ? onGiven?.(name, value)
        : setOwn((s) => (s[name] === value ? s : { ...s, [name]: value })),
    [given, onGiven],
  );
  const answer = useMemo(
    () => ({ scope, set, given, ask, asking, id, written, over }),
    [scope, set, given, ask, asking, id, written, over],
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
