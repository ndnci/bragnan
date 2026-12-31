import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { useLocale } from "use-intl";
import type { Scope } from "@bragnan/client/formula";
import type { RequestOptions } from "@bragnan/client/requestLimits";
import { fillIn, writeNumber, type Measure } from "@bragnan/client/measure";

/** Sends the message that follows in the conversation, with what it is given besides its words. */
export type Ask = (text: string, given?: Partial<RequestOptions>) => void;

/** Where the answers of other models go (ADR-0200): the requests that begin, and the way to one of them. */
export interface Compared {
  onStarted: (ids: string[]) => void;
  onGo: (id: string) => void;
}

interface Answer {
  /** What the sliders and fields of this answer are at, by the name formulas call them. */
  scope: Scope;
  set: (name: string, value: number) => void;
  /** Those that come from the page around (ADR-0285): a control never puts its first value in the place of theirs. */
  given: Scope;
  /** Sends the next message of this conversation. */
  ask: Ask;
  asking: boolean;
  /** The request it answers: the server keeps the pictures of its pages under it. */
  id: string;
  /** The answer is whole and kept: the server knows what it holds. */
  written: boolean;
  /** Something else was asked after it, or it is only read. */
  over?: boolean;
  /** Not there where comparing is turned off. */
  compared?: Compared;
}

const NOTHING: Scope = {};

const AnswerContext = createContext<Answer>({
  scope: {},
  set: () => undefined,
  given: {},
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
  over = false,
  compared,
  given = NOTHING,
  onGiven,
  children,
}: {
  id: string;
  ask: Ask;
  asking: boolean;
  written: boolean;
  over?: boolean;
  compared?: Compared;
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
    () => ({ scope, set, given, ask, asking, id, written, over, compared }),
    [scope, set, given, ask, asking, id, written, over, compared],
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
