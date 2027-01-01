"use client";

import { isAsking } from "@bragnan/client/asking";
import { Button, FileButton, Progress } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconDeviceDesktop, IconFileCheck, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import {
  dropBrowserFiles,
  giveBrowserFiles,
  sendBrowserFile,
  sendBrowserStoredFile,
  useFiles,
} from "@/lib/api";
import type { Schemas } from "@bragnan/sdk";
import { MAX_FILES_AT_ONCE, notGiven } from "@/lib/liveBrowser";
import { Explained } from "./Explain";
import { Notice } from "./Notice";
import { MultiSelect, Select } from "./Select";

/** What the page asks files for, as the `files` event of the pictures says it (ADR-0242). */
export interface AskedFiles {
  id: number;
  /** The site they go to: that of the part of the page that asks. */
  host: string;
  multiple: boolean;
  /** A whole folder is wanted: it cannot be given. */
  folder: boolean;
  /** The kinds the page takes, as its field writes them. */
  accept: string;
}

type Chosen = { name: string; send: (signal: AbortSignal, on: (part: number) => void) => Promise<string> };

/**
 * The files the person gives to the page they drive: sent to the browser one by one, then given to the page all
 * together. Nothing is given when one of them did not arrive, or when they change their mind.
 */
export function useGiveFiles(
  runId: string,
  asks: AskedFiles | null,
  told: { onError: (e: unknown) => void; onPage: (page: Schemas["BrowserInputResult"]) => void },
) {
  const [sending, setSending] = useState<{ name: string; part: number } | null>(null);
  const [given, setGiven] = useState<string | null>(null);
  const [problem, setProblem] = useState<ReturnType<typeof notGiven>>(null);
  const going = useRef<AbortController | null>(null);
  // The window was closed: what is on its way stops.
  useEffect(() => () => going.current?.abort(), []);

  const give = async (chosen: Chosen[]) => {
    if (!asks || asks.folder || going.current || chosen.length === 0) return;
    const over = new AbortController();
    going.current = over;
    setGiven(null);
    setProblem(null);
    const refs: string[] = [];
    try {
      for (const file of chosen) {
        setSending({ name: file.name, part: 0 });
        refs.push(await file.send(over.signal, (part) => setSending({ name: file.name, part })));
        if (over.signal.aborted) throw new Error("stopped");
      }
      told.onPage(await giveBrowserFiles(runId, { id: asks.id, refs }));
      setGiven(asks.host);
    } catch (e) {
      // They take no room in the browser. The page still asks: another try is possible.
      if (refs.length) await dropBrowserFiles(runId, { refs }).catch(() => undefined);
      if (!over.signal.aborted) told.onError(e);
    } finally {
      going.current = null;
      setSending(null);
    }
  };

  return {
    sending,
    given,
    problem,
    fromDevice: (files: File[]) => {
      if (!asks || files.length === 0) return;
      const wrong = notGiven(files, asks.multiple);
      setProblem(wrong);
      if (wrong) return;
      void give(
        files.map((f) => ({
          name: f.name,
          send: async (signal, on) => (await sendBrowserFile(runId, f, on, signal)).ref,
        })),
      );
    },
    fromFiles: (files: { id: string; name: string }[]) =>
      give(
        files.map((f) => ({
          name: f.name,
          send: async () => (await sendBrowserStoredFile(runId, f.id)).ref,
        })),
      ),
    cancel: () => {
      going.current?.abort();
      setGiven(null);
      setProblem(null);
      if (asks) void dropBrowserFiles(runId, { id: asks.id, refs: [] }).catch(told.onError);
    },
    forget: () => setGiven(null),
  };
}

/** The page asks for files: which ones, from where, and to whom they go. */
export function LiveFiles({ asks, files }: { asks: AskedFiles; files: ReturnType<typeof useGiveFiles> }) {
  const t = useTranslations("live.files");
  const tips = useTranslations("tips.browser");
  const format = useFormatter();
  const multiple = String(asks.multiple);
  const [chosen, setChosen] = useState<{ id: string; name: string }[]>([]);
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const stored = useFiles({ q: q || undefined });
  const listed = (stored.data?.files ?? []).map((f) => ({ id: f.id, name: f.name }));
  const all = [...chosen, ...listed.filter((f) => !chosen.some((c) => c.id === f.id))];
  const { sending, problem } = files;
  const list = {
    className: "min-w-[14rem] flex-1",
    label: t("stored"),
    data: all.map((f) => ({ value: f.id, label: f.name })),
    searchValue: search,
    onSearchChange: setSearch,
    searching: search.trim() !== q || isAsking(stored),
    nothingFoundMessage: t("none"),
  };

  return (
    <section
      aria-label={t("asks", { site: asks.host, multiple })}
      className="flex flex-col gap-2 rounded-xl border border-accent/40 bg-bg p-3 text-sm"
      data-testid="live-files"
    >
      <div className="flex flex-wrap items-start gap-2">
        <p className="m-0 min-w-0 flex-1 font-medium [overflow-wrap:anywhere]" role="status">
          {t("asks", { site: asks.host, multiple })}
        </p>
        <Explained info={tips("giveNothing")}>
          <Button
            className="shrink-0"
            size="compact-sm"
            variant="subtle"
            color="gray"
            leftSection={<IconX size={14} />}
            onClick={files.cancel}
          >
            {t("cancel")}
          </Button>
        </Explained>
      </div>
      {!asks.folder && (
        <p className="m-0 text-xs text-muted [overflow-wrap:anywhere]">
          {t("where", { site: asks.host })} {t("limits")}
        </p>
      )}
      {asks.folder ? (
        <Notice tone="warn">{t("folder")}</Notice>
      ) : sending ? (
        <div className="flex flex-col gap-1" role="status">
          <p className="m-0 text-xs [overflow-wrap:anywhere]">
            {t("sending", { name: sending.name })}{" "}
            {sending.part > 0 &&
              t("progress", { percent: format.number(sending.part, { style: "percent" }) })}
          </p>
          <Progress
            value={sending.part > 0 ? sending.part * 100 : 100}
            animated={sending.part === 0 || sending.part === 1}
            aria-label={t("sending", { name: sending.name })}
          />
        </div>
      ) : (
        <>
          <div className="flex flex-wrap items-end gap-x-3 gap-y-2">
            <FileButton
              multiple={asks.multiple}
              accept={asks.accept || undefined}
              onChange={(picked: File | File[] | null) => {
                files.fromDevice(Array.isArray(picked) ? picked : picked ? [picked] : []);
              }}
            >
              {(props) => (
                <Button size="sm" leftSection={<IconDeviceDesktop size={16} />} {...props}>
                  {t("device")}
                </Button>
              )}
            </FileButton>
            {asks.multiple ? (
              <MultiSelect
                {...list}
                placeholder={chosen.length ? undefined : t("storedPlaceholder")}
                value={chosen.map((f) => f.id)}
                maxValues={MAX_FILES_AT_ONCE}
                onChange={(ids) => setChosen(all.filter((f) => ids.includes(f.id)))}
              />
            ) : (
              <Select
                {...list}
                placeholder={t("storedPlaceholder")}
                value={chosen[0]?.id ?? null}
                onChange={(id) => setChosen(all.filter((f) => f.id === id))}
              />
            )}
            {chosen.length > 0 && (
              <Button
                size="sm"
                variant="light"
                leftSection={<IconFileCheck size={16} />}
                onClick={() => void files.fromFiles(chosen)}
              >
                {t("give")}
              </Button>
            )}
          </div>
          <p className="m-0 text-xs text-muted">{t("deviceHint", { multiple })}</p>
          {problem && (
            <Notice tone="warn" role="alert">
              {t(problem)}
            </Notice>
          )}
        </>
      )}
    </section>
  );
}
