"use client";

import { ActionIcon, Progress, Tooltip } from "@mantine/core";
import { IconCircleCheck, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import type { Schemas } from "@bragnan/sdk";
import { ApiError } from "@bragnan/sdk";
import { sendToServerTerminal } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { CopyIcon } from "../Copy";
import { Notice } from "../Notice";

interface Sent {
  key: number;
  name: string;
  /** From 0 to 1. */
  part: number;
  stop: AbortController;
  got?: Schemas["ServerTerminalFile"];
  error?: unknown;
}

/** Files on their way to the server, one after the other, and where each landed. */
export function useSentFiles(id: string, onThere: (path: string) => void) {
  const [all, setAll] = useState<Sent[]>([]);
  const last = useRef(0);
  const before = useRef<Promise<unknown>>(Promise.resolve());
  const going = useRef(new Set<AbortController>());
  const there = useRef(onThere);
  useEffect(() => {
    there.current = onThere;
  });
  useEffect(() => {
    const now = going.current;
    return () => now.forEach((one) => one.abort());
  }, []);

  const change = (key: number, to: Partial<Sent>) =>
    setAll((now) => now.map((f) => (f.key === key ? { ...f, ...to } : f)));

  const send = useCallback(
    (files: File[], apart = false) => {
      for (const file of files) {
        const key = ++last.current;
        const stop = new AbortController();
        going.current.add(stop);
        // What is over makes room for what comes.
        setAll((now) => [...now.filter((f) => !f.got), { key, name: file.name, part: 0, stop }]);
        before.current = before.current.then(async () => {
          if (stop.signal.aborted) return;
          try {
            const got = await sendToServerTerminal(
              id,
              file,
              apart,
              (part) => change(key, { part }),
              stop.signal,
            );
            change(key, { got });
            there.current(got.path);
          } catch (error) {
            if (!stop.signal.aborted) change(key, { error });
          } finally {
            going.current.delete(stop);
          }
        });
      }
    },
    [id],
  );
  const remove = (file: Sent) => {
    file.stop.abort();
    setAll((now) => now.filter((f) => f.key !== file.key));
  };
  return { all, send, remove };
}

/** Under the terminal: each file, how far it is, then where it is on the server. */
export function SentFiles({ files }: { files: ReturnType<typeof useSentFiles> }) {
  const t = useTranslations("serverTerminal.files");
  const tc = useTranslations();
  if (files.all.length === 0) return null;
  const why = (e: unknown) => {
    if (e instanceof ApiError) {
      if (e.status === 413) return t("tooLarge");
      const code = e.fields.find((f) => f.field === "file")?.code;
      if (code === "no_room" || code === "no_folder" || code === "cut") return t(code);
    }
    return errorMessage(e, tc);
  };
  return (
    <ul className="m-0 flex list-none flex-col gap-1.5 p-0 text-xs" aria-label={t("label")}>
      {files.all.map((f) => {
        const over = f.got || f.error;
        const label = t(over ? "putAway" : "stop", { name: f.name });
        return (
          <li key={f.key} className="flex items-center gap-2">
            <div className="min-w-0 flex-1 [overflow-wrap:anywhere]" role="status">
              {f.error ? (
                <Notice role="alert">{t("failed", { name: f.name, why: why(f.error) })}</Notice>
              ) : f.got ? (
                <span className="flex items-center gap-1.5">
                  <IconCircleCheck size={15} className="shrink-0 text-ok" aria-hidden="true" />
                  <span className="min-w-0">{t(f.got.landed, { path: f.got.path })}</span>
                  <CopyIcon value={f.got.path} />
                </span>
              ) : (
                <>
                  <span className="mb-1 block truncate">{t("sending", { name: f.name })}</span>
                  <Progress
                    size="sm"
                    value={f.part > 0 ? f.part * 100 : 100}
                    animated={f.part === 0 || f.part === 1}
                    aria-label={t("sending", { name: f.name })}
                  />
                </>
              )}
            </div>
            <Tooltip label={label}>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                aria-label={label}
                onClick={() => files.remove(f)}
              >
                <IconX size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </li>
        );
      })}
    </ul>
  );
}
