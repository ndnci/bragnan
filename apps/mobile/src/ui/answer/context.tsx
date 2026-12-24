import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { useLocale } from "use-intl";
import type { Scope } from "@bragnan/client/formula";
import { fillIn, writeNumber, type Measure } from "@bragnan/client/measure";

interface Answer {
  /** What the sliders and fields of this answer are at, by the name formulas call them. */
  scope: Scope;
  set: (name: string, value: number) => void;
  /** Sends the next message of this conversation. */
  ask: (text: string) => void;
  asking: boolean;
  /** The request it answers: the server keeps the pictures of its pages under it. */
  id: string;
  /** The answer is whole and kept: the server knows what it holds. */
  written: boolean;
}

const AnswerContext = createContext<Answer>({
  scope: {},
  set: () => undefined,
  ask: () => undefined,
  asking: false,
  id: "",
  written: false,
});
export const useAnswer = () => useContext(AnswerContext);

/** What the parts of one answer share: a slider changes the formulas of all of them. */
export function AnswerValues({
  id,
  ask,
  asking,
  written,
  children,
}: {
  id: string;
  ask: (text: string) => void;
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
