"use client";

import { Button, Progress } from "@mantine/core";
import { Unfold } from "@/components/Unfold";
import { Alert } from "@/components/Alert";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { confirmAction } from "@/lib/confirm";
import { codeMessage } from "@/lib/errors";
import { tableKeys, useStopImport, useTableImports, type TableImport } from "@/lib/tables";
import { useNotify } from "../ui";

const REASONS = ["table_full", "table_gone", "stopped"] as const;

/** The file that fills this table: how far it is, then what could not be kept. */
export function ImportState({ table }: { table: string }) {
  const qc = useQueryClient();
  const imports = useTableImports();
  const last = imports.data?.find((x) => x.table_id === table);
  const running = last?.status === "running";
  const was = useRef(false);
  // The rows and their number are read again at the end; while it runs, every few seconds as for any open table.
  useEffect(() => {
    if (was.current && !running) void qc.invalidateQueries({ queryKey: tableKeys.all });
    was.current = running;
  }, [running, qc]);
  if (!last || last.status === "cancelled") return null;
  return running ? <Running of={last} /> : <Over of={last} />;
}

function Running({ of }: { of: TableImport }) {
  const t = useTranslations("tables.import");
  const stop = useStopImport();
  const notify = useNotify();
  const percent = of.total > 0 ? Math.round((of.done / of.total) * 100) : 0;
  const ask = async () => {
    const yes = await confirmAction({
      message: t("stopConfirm", { name: of.file_name, count: of.done }),
      confirmLabel: t("stop"),
    });
    if (yes) stop.mutate(of.id, { onError: notify.error });
  };
  return (
    <Alert color="accent" title={t("running", { name: of.file_name })}>
      <div className="flex flex-col gap-3">
        <Progress value={percent} aria-label={t("running", { name: of.file_name })} animated />
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs">{t("progress", { done: of.done, total: of.total })}</span>
          <Button size="compact-sm" variant="default" loading={stop.isPending} onClick={() => void ask()}>
            {t("stop")}
          </Button>
        </div>
      </div>
    </Alert>
  );
}

function Over({ of }: { of: TableImport }) {
  const t = useTranslations("tables.import");
  const tc = useTranslations();
  const locale = useLocale();
  const forget = useStopImport();
  const notify = useNotify();
  const [open, setOpen] = useState(false);
  const failed = of.status === "failed";
  const lost = of.skipped > 0 || of.emptied > 0;
  const reason = REASONS.find((r) => r === of.error_code) ?? "stopped";
  const kept = [
    of.created > 0 && t("created", { count: of.created }),
    of.updated > 0 && t("updated", { count: of.updated }),
    of.skipped > 0 && t("skipped", { count: of.skipped }),
    of.emptied > 0 && t("emptied", { count: of.emptied }),
  ].filter((x): x is string => !!x);
  return (
    <Alert
      color={failed ? "red" : lost ? "orange" : "teal"}
      title={t(failed ? "failed" : "done", { name: of.file_name })}
      withCloseButton
      closeButtonLabel={t("forget")}
      onClose={() => forget.mutate(of.id, { onError: notify.error })}
    >
      <div className="flex flex-col items-start gap-2">
        {failed && <p className="m-0">{t(`reasons.${reason}`)}</p>}
        {kept.length > 0 && (
          <p className="m-0">{new Intl.ListFormat(locale, { type: "unit" }).format(kept)}</p>
        )}
        {of.notes.length > 0 && (
          <Unfold size="compact-sm" closed="default" open={open} onToggle={() => setOpen(!open)}>
            {open ? t("hideNotes") : t("showNotes")}
          </Unfold>
        )}
        {open && (
          <ul className="m-0 flex max-h-60 w-full list-none flex-col gap-1 overflow-y-auto p-0 text-xs">
            {of.notes.map((n, i) => (
              <li key={i} className="[overflow-wrap:anywhere]">
                {n.column
                  ? t("noteCell", { row: n.row, column: n.column, value: n.value ?? "•••" })
                  : t("noteRow", { row: n.row })}{" "}
                <span className="text-muted">{codeMessage(n.code, tc)}</span>
              </li>
            ))}
            {of.skipped + of.emptied > of.notes.length && (
              <li className="text-muted">
                {t("moreNotes", { count: of.skipped + of.emptied - of.notes.length })}
              </li>
            )}
          </ul>
        )}
      </div>
    </Alert>
  );
}
