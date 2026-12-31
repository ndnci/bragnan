"use client";

import {
  IconFile,
  IconFileSpreadsheet,
  IconFileText,
  IconFileTypeDocx,
  IconFileTypePdf,
  IconFileTypePpt,
  IconFileZip,
  IconMovie,
  IconMusic,
  IconPhoto,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { FileEntry } from "@/lib/api";
import { InfoBadge } from "../../Explain";
import { officeKind } from "./format";

export function FileIcon({ mime, size = 18 }: { mime: string; size?: number }) {
  const props = { size, stroke: 1.6, "aria-hidden": true } as const;
  if (mime.startsWith("image/")) return <IconPhoto {...props} />;
  if (mime.startsWith("video/")) return <IconMovie {...props} />;
  if (mime.startsWith("audio/")) return <IconMusic {...props} />;
  if (mime === "application/pdf") return <IconFileTypePdf {...props} />;
  const office = officeKind(mime);
  if (office === "word") return <IconFileTypeDocx {...props} />;
  if (office === "sheets") return <IconFileSpreadsheet {...props} />;
  if (office === "slides") return <IconFileTypePpt {...props} />;
  if (mime.startsWith("text/")) return <IconFileText {...props} />;
  if (mime.includes("zip") || mime.includes("compressed") || mime.includes("tar"))
    return <IconFileZip {...props} />;
  return <IconFile {...props} />;
}

/** Badges shared by the list and the details: who made it and its malware scan state. */
export function FileBadges({ file }: { file: FileEntry }) {
  const t = useTranslations("files");
  const source = (file.provenance as { source?: string } | null)?.source;
  return (
    <>
      {(source === "agent" || source === "created") && (
        <InfoBadge info={t("byAgentInfo")} size="xs" variant="light" color="accent">
          {t("byAgent")}
        </InfoBadge>
      )}
      {file.scan_status === "infected" && (
        <InfoBadge info={t("scanInfo.infected")} size="xs" variant="light" color="red">
          {t("scan.infected")}
        </InfoBadge>
      )}
      {file.scan_status === "pending" && (
        <InfoBadge info={t("scanInfo.pending")} size="xs" variant="light" color="yellow">
          {t("scan.pending")}
        </InfoBadge>
      )}
    </>
  );
}
