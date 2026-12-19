"use client";

import { IconPaperclip } from "@tabler/icons-react";
import { useTranslations } from "next-intl";

/** The names of the files sent with a request. */
export function Attached({ files }: { files: string[] }) {
  const t = useTranslations("run");
  if (files.length === 0) return null;
  return (
    <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0 text-xs text-muted" aria-label={t("attached")}>
      {files.map((name, i) => (
        <li
          key={`${name}-${i}`}
          className="inline-flex items-center gap-1 rounded-lg bg-surface-2 px-2 py-0.5 [overflow-wrap:anywhere]"
        >
          <IconPaperclip size={12} className="shrink-0" aria-hidden="true" />
          {name}
        </li>
      ))}
    </ul>
  );
}
