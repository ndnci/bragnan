/** What the widgets of a page share (ADR-0285), as on the web. */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useLocale, useTranslations } from "use-intl";
import { localDay } from "@bragnan/client/health";
import {
  blankNames,
  fillMarkdown,
  fillNames,
  recount,
  writeValue,
  type Sourced,
  type ValueWords,
  type Worth,
} from "@bragnan/client/values";
import { ApiError } from "@bragnan/sdk";
import type { Page } from "@/pages";
import { useReadings, useSaveValue, useValuesOf, type PageValue } from "@/values";
import { useFailure } from "../failure";
import { Notice } from "../kit";

interface Shared {
  values: readonly PageValue[];
  /** Changes what one is worth. */
  change?: (id: string, worth: unknown) => void;
  /** Why the last change was refused. */
  refused?: unknown;
}

const Data = createContext<Shared | null>(null);
const NONE: Shared = { values: [] };
/** The data of the page around; none outside of one. */
export const usePageData = (): Shared => useContext(Data) ?? NONE;

/** How long somebody stops typing or sliding before the server is told. */
const PAUSE = 400;

/** Gives the widgets of a page its data. What is typed in one is in all of them at once, then on every device. */
export function PageData({ page, children }: { page: Page; children: ReactNode }) {
  const read = useValuesOf(page.id).data;
  useReadings(read, page.id);
  const { mutate, error } = useSaveValue();
  /** What was typed and that the server has not kept yet. */
  const [typed, setTyped] = useState<Readonly<Record<string, unknown>>>({});
  const waiting = useRef(new Map<string, { timer: ReturnType<typeof setTimeout>; send: () => void }>());

  const change = useCallback(
    (id: string, worth: unknown) => {
      setTyped((all) => ({ ...all, [id]: worth }));
      clearTimeout(waiting.current.get(id)?.timer);
      const send = () => {
        waiting.current.delete(id);
        mutate(
          { id, value: worth as PageValue["value"] },
          {
            // Something else may have been typed meanwhile: that stays.
            onSettled: () =>
              setTyped((all) => {
                if (all[id] !== worth || waiting.current.has(id)) return all;
                const { [id]: _, ...rest } = all;
                return rest;
              }),
          },
        );
      };
      waiting.current.set(id, { send, timer: setTimeout(send, PAUSE) });
    },
    [mutate],
  );
  // Leaving the page keeps what was just typed.
  useEffect(() => {
    const all = waiting.current;
    return () => {
      for (const { timer, send } of [...all.values()]) {
        clearTimeout(timer);
        send();
      }
    };
  }, []);

  const shared = useMemo(() => {
    const kept = read ?? [];
    const now = kept.map((v) => (v.id in typed ? { ...v, value: typed[v.id] as PageValue["value"] } : v));
    const values =
      Object.keys(typed).length > 0
        ? (recount(now as (PageValue & Sourced)[], localDay(new Date())) as PageValue[])
        : now;
    return { values, change, refused: error };
  }, [read, typed, change, error]);
  return <Data.Provider value={shared}>{children}</Data.Provider>;
}

function useWords(): ValueWords {
  const locale = useLocale();
  const t = useTranslations("shared.pages.data");
  return useMemo(() => ({ locale, yes: t("yes"), no: t("no") }), [locale, t]);
}

/** Writes what a value is worth in the person's language; `null` when it is worth nothing. */
export function useWriteValue() {
  const words = useWords();
  return useCallback((value: Worth) => writeValue(value, words), [words]);
}

/** Texts with what the data they name is worth: `plain` for a title, `markdown` for a note. */
export function useFill() {
  const words = useWords();
  const data = useContext(Data);
  return useMemo(
    () => ({
      plain: (text: string) => (data ? fillNames(text, data.values, words) : blankNames(text)),
      markdown: (text: string) => (data ? fillMarkdown(text, data.values, words) : text),
    }),
    [data, words],
  );
}

/** Why data was refused: what is wrong with a field, when the server says which. */
export function Refused({ error }: { error: unknown }) {
  const t = useTranslations("shared.pages.refused");
  const failure = useFailure();
  if (!error) return null;
  const code = error instanceof ApiError ? error.fields.find((f) => t.has(f.code))?.code : undefined;
  return <Notice tone="danger">{code ? t(code) : failure(error)}</Notice>;
}
