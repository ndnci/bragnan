"use client";

import { useLocale, useTranslations } from "next-intl";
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
import type { Page } from "@/lib/pages";
import { useReadings, useUpdateValue, useValuesOf, type PageValue } from "@/lib/values";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { useNotify } from "../panels/ui";

/** What the widgets of a page share (ADR-0285). */
interface Shared {
  values: readonly (Worth & Partial<Omit<PageValue, keyof Worth>>)[];
  /** Changes what one is worth; absent where a page is only read. */
  change?: (id: string, worth: unknown) => void;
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
  const { mutate } = useUpdateValue();
  const notify = useNotify();
  const tz = useTimeZone();
  /** What was typed and that the server has not kept yet. */
  const [typed, setTyped] = useState<Readonly<Record<string, unknown>>>({});
  const waiting = useRef(new Map<string, { timer: number; send: () => void }>());

  const refused = useRef(notify.error);
  useEffect(() => {
    refused.current = notify.error;
  });
  const change = useCallback(
    (id: string, worth: unknown) => {
      setTyped((all) => ({ ...all, [id]: worth }));
      window.clearTimeout(waiting.current.get(id)?.timer);
      const send = () => {
        waiting.current.delete(id);
        mutate(
          { id, value: worth as PageValue["value"] },
          {
            onError: (e) => refused.current(e),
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
      waiting.current.set(id, { send, timer: window.setTimeout(send, PAUSE) });
    },
    [mutate],
  );
  // Leaving the page keeps what was just typed.
  useEffect(() => {
    const all = waiting.current;
    return () => {
      for (const { timer, send } of [...all.values()]) {
        window.clearTimeout(timer);
        send();
      }
    };
  }, []);

  const shared = useMemo(() => {
    const kept = read ?? [];
    const now = kept.map((v) => (v.id in typed ? { ...v, value: typed[v.id] as PageValue["value"] } : v));
    const values =
      Object.keys(typed).length > 0
        ? (recount(now as (PageValue & Sourced)[], zonedParts(new Date(), tz).date) as PageValue[])
        : now;
    return { values, change };
  }, [read, typed, change, tz]);
  return <Data.Provider value={shared}>{children}</Data.Provider>;
}

/** The data of a page that is only read, as visitors of the web see it. */
export function ShownData({ values, children }: { values: readonly Worth[]; children: ReactNode }) {
  const shared = useMemo(() => ({ values }), [values]);
  return <Data.Provider value={shared}>{children}</Data.Provider>;
}

function useWords(): ValueWords {
  const locale = useLocale();
  const t = useTranslations("pages.data");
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
