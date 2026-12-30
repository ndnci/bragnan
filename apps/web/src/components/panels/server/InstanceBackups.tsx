"use client";

import { Button } from "@mantine/core";
import { IconDatabase, IconLock, IconRestore } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { Command } from "@/components/Copy";
import { DisabledReason } from "@/components/Explain";
import type { InstanceBackup, ServerAction } from "@/lib/api";
import { useMoment, useRelativeTime } from "@/lib/time";
import { useFileSize } from "../agentImport/ImportCards";

/** The ones in sight before the older ones are asked for. */
const SHOWN = 5;

/** The backups in the install's folder, newest first, each with its way back (ADR-0136). */
export function InstanceBackups({
  backups,
  installer,
  folder,
  busy,
  onAction,
}: {
  backups: InstanceBackup[];
  /** The installer as a command, for a backup that is restored from the server. */
  installer: string;
  folder: string;
  busy: string | null;
  onAction: (a: ServerAction) => void;
}) {
  const t = useTranslations("server.backups");
  const [all, setAll] = useState(false);
  const shown = all ? backups : backups.slice(0, SHOWN);
  return (
    <section className="flex flex-col gap-2" aria-labelledby="server-backups-list">
      <h3 id="server-backups-list" className="m-0 text-[13px] font-medium">
        {t("list")}
      </h3>
      {backups.length === 0 ? (
        <p className="m-0 text-xs text-muted">{t("none")}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" data-testid="instance-backups">
          {shown.map((b) => (
            <Row
              key={b.file}
              backup={b}
              command={`${installer} restore ${folder ? `${folder}/` : ""}backups/${b.file}${b.blocked === "encrypted" ? " --identity KEY.txt" : ""}`}
              busy={busy}
              onRestore={() => onAction({ kind: "restore", file: b.file, with_version: false })}
            />
          ))}
        </ul>
      )}
      {backups.length > shown.length && (
        <Button variant="subtle" size="xs" className="self-start" onClick={() => setAll(true)}>
          {t("more", { count: backups.length - shown.length })}
        </Button>
      )}
    </section>
  );
}

function Row({
  backup: b,
  command,
  busy,
  onRestore,
}: {
  backup: InstanceBackup;
  command: string;
  busy: string | null;
  onRestore: () => void;
}) {
  const t = useTranslations("server.backups");
  const moment = useMoment();
  const ago = useRelativeTime();
  const size = useFileSize();
  const Mark = b.blocked === "encrypted" ? IconLock : IconDatabase;
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-2xl border border-line bg-surface p-3">
      <Mark size={18} className="shrink-0 text-muted" aria-hidden="true" />
      <div className="flex min-w-40 flex-1 flex-col">
        <b className="text-[13px] font-medium">{moment(b.made_at)}</b>
        <small className="text-[11px] text-muted">
          {[ago(b.made_at), size(b.bytes), b.version && `Bragnan ${b.version}`].filter(Boolean).join(" · ")}
        </small>
      </div>
      {!b.blocked && (
        <DisabledReason reason={busy}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconRestore size={14} />}
            disabled={Boolean(busy)}
            onClick={onRestore}
          >
            {t("restore")}
          </Button>
        </DisabledReason>
      )}
      {b.blocked && (
        <div className="flex basis-full flex-col gap-1.5 text-xs text-muted">
          <p className="m-0">{t(`blocked.${b.blocked}`)}</p>
          {b.blocked !== "no_room" && <Command>{command}</Command>}
        </div>
      )}
    </li>
  );
}
