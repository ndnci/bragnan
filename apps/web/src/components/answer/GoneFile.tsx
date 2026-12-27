"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useGoneFile } from "@/lib/api";
import { FileIcon } from "../panels/files/Rows";

/**
 * What a conversation keeps of a file that was deleted for good, where it was: its name and the day, on one line.
 * `at` when it is known already; it is asked otherwise.
 */
export function GoneFile({ id, name, mime, at }: { id: string; name?: string; mime?: string; at?: string }) {
  const t = useTranslations("files");
  const format = useFormatter();
  const { data } = useGoneFile(at ? undefined : id);
  const day = at ?? data?.deleted_at;
  return (
    <span className="gone-file" data-testid="gone-file">
      <FileIcon mime={mime ?? data?.mime ?? ""} size={14} />
      <span className="gone-file-name">{data?.name ?? name}</span>
      <span className="gone-file-day">
        {day ? t("deletedOn", { date: format.dateTime(new Date(day), { dateStyle: "long" }) }) : t("gone")}
      </span>
    </span>
  );
}
