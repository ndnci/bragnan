"use client";

import { useTranslations } from "next-intl";
import { useState } from "react";
import { Unfold } from "@/components/Unfold";
import { codeMessage } from "@/lib/errors";
import type { TableImport } from "@/lib/tables";

/** What a file or another service holds that the table could not keep, line by line. */
export function NotKept({ of }: { of: Pick<TableImport, "notes" | "skipped" | "emptied"> }) {
  const t = useTranslations("tables.import");
  const tc = useTranslations();
  const [open, setOpen] = useState(false);
  if (of.notes.length === 0) return null;
  const more = of.skipped + of.emptied - of.notes.length;
  return (
    <>
      <Unfold size="compact-sm" closed="default" open={open} onToggle={() => setOpen(!open)}>
        {open ? t("hideNotes") : t("showNotes")}
      </Unfold>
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
          {more > 0 && <li className="text-muted">{t("moreNotes", { count: more })}</li>}
        </ul>
      )}
    </>
  );
}
