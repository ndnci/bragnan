"use client";

import { IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useGoneFile } from "@/lib/api";
import { InfoBadge } from "../Explain";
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
      <InfoBadge
        info={t("goneInfo")}
        size="sm"
        tt="none"
        variant="light"
        color="red"
        leftSection={<IconTrash size={11} aria-hidden="true" />}
      >
        {day ? t("deletedOn", { date: format.dateTime(new Date(day), { dateStyle: "medium" }) }) : t("gone")}
      </InfoBadge>
    </span>
  );
}
