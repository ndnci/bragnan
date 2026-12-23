"use client";

import { ActionIcon, Alert, Button, Loader, Tooltip } from "@mantine/core";
import {
  IconArrowBackUp,
  IconDeviceFloppy,
  IconFileImport,
  IconHistory,
  IconRestore,
  IconTrash,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  underWay,
  useDeleteMemberBackup,
  useMakeMemberBackup,
  useMemberBackups,
  type MemberBackup,
} from "@/lib/api";
import { COUNTED } from "@/lib/backups";
import { confirmAction } from "@/lib/confirm";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge } from "../Explain";
import { useFileSize } from "./agentImport/ImportCards";
import { AskGoBack, GoingBack, LastGoBack } from "./backups/GoBack";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const LOOK: Record<MemberBackup["reason"], { icon: Icon; color: string }> = {
  asked: { icon: IconDeviceFloppy, color: "blue" },
  before_import: { icon: IconFileImport, color: "violet" },
  before_undo: { icon: IconArrowBackUp, color: "orange" },
  before_restore: { icon: IconHistory, color: "teal" },
};

const LEFT = ["account", "rights", "connections", "money", "private", "outside"] as const;

/** 23 December 2026, 21:40. */
export function useMoment() {
  const format = useFormatter();
  return (at: string) => format.dateTime(new Date(at), { dateStyle: "long", timeStyle: "short" });
}

/** My Bragnan → Backups (ADR-0136): everything the person has at one moment, and going back to it. */
export function BackupsSettings() {
  const t = useTranslations("memberBackups");
  const why = useTranslations("errors.fields");
  const notify = useNotify();
  const data = useMemberBackups();
  const make = useMakeMemberBackup();
  const [asked, setAsked] = useState<MemberBackup | null>(null);
  const [following, setFollowing] = useState(false);
  const backups = data.data?.backups ?? [];
  const last = data.data?.restores[0];
  const going = Boolean(last && underWay(last));
  const full =
    backups.filter((b) => b.reason === "asked" && b.status !== "failed").length >= (data.data?.at_most ?? 1);
  const making = backups.some(underWay);

  return (
    <div className="flex flex-col gap-4">
      {last && <LastGoBack last={last} onShow={() => setFollowing(true)} />}
      <Card
        id="member-backups"
        title={t("title")}
        intro={t("intro")}
        actions={
          <DisabledReason reason={going ? why("going_back") : full ? t("full") : null}>
            <Button
              size="xs"
              leftSection={<IconDeviceFloppy size={14} />}
              disabled={full || going}
              loading={make.isPending || making}
              onClick={() => make.mutate(undefined, { onError: notify.error })}
            >
              {t("now")}
            </Button>
          </DisabledReason>
        }
      >
        <p className="m-0 text-xs text-muted">{t("byItself")}</p>
        {data.isPending ? (
          <ListSkeleton />
        ) : backups.length === 0 ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" data-testid="member-backups">
            {backups.map((b) => (
              <BackupRow key={b.id} backup={b} busy={going} onRestore={() => setAsked(b)} />
            ))}
          </ul>
        )}
      </Card>
      <Card id="member-backups-left" title={t("left.title")} intro={t("left.intro")}>
        <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-[13px]">
          {LEFT.map((what) => (
            <li key={what}>{t(`left.${what}`)}</li>
          ))}
        </ul>
      </Card>
      <AskGoBack
        backup={asked}
        onClose={() => setAsked(null)}
        onStarted={() => {
          setAsked(null);
          setFollowing(true);
        }}
      />
      {last && <GoingBack last={last} opened={following} onClose={() => setFollowing(false)} />}
    </div>
  );
}

function BackupRow({
  backup: b,
  busy,
  onRestore,
}: {
  backup: MemberBackup;
  busy: boolean;
  onRestore: () => void;
}) {
  const t = useTranslations("memberBackups");
  const tc = useTranslations("common");
  const why = useTranslations("errors.fields");
  const notify = useNotify();
  const moment = useMoment();
  const ago = useRelativeTime();
  const size = useFileSize();
  const forget = useDeleteMemberBackup();
  const { icon: Mark, color } = LOOK[b.reason];
  const counts = COUNTED.filter((k) => b.counts[k] > 0);
  const remove = async () => {
    if (
      await confirmAction({
        message: t("deleteConfirm", { date: moment(b.created_at) }),
        confirmLabel: tc("delete"),
      })
    )
      forget.mutate(b.id, { onError: notify.error });
  };
  return (
    <li className="flex flex-wrap items-start gap-3 rounded-2xl border border-line bg-surface p-3">
      <span
        className="flex size-9 shrink-0 items-center justify-center rounded-xl"
        style={{
          color: `var(--mantine-color-${color}-filled)`,
          background: `color-mix(in srgb, var(--mantine-color-${color}-filled) 16%, transparent)`,
        }}
      >
        <Mark size={20} aria-hidden="true" />
      </span>
      <div className="flex min-w-56 flex-1 flex-col gap-1">
        <div className="flex flex-wrap items-center gap-2">
          <b className="text-[13px] font-medium">{moment(b.created_at)}</b>
          <InfoBadge info={t(`reasonInfo.${b.reason}`)} color={color} variant="light" size="sm">
            {t(`reasons.${b.reason}`)}
          </InfoBadge>
        </div>
        {underWay(b) ? (
          <span className="flex items-center gap-2 text-xs text-muted" role="status">
            <Loader size={12} />
            {t("making")}
          </span>
        ) : b.status === "failed" ? (
          <Alert color="red" p="xs">
            {t("failed")}
          </Alert>
        ) : (
          <>
            <p className="m-0 text-xs text-ink">
              {counts.length > 0
                ? counts.map((k) => t(`counts.${k}`, { count: b.counts[k] })).join(" · ")
                : t("nothing")}
            </p>
            <small className="text-[11px] text-muted">
              {[
                ago(b.created_at),
                t("size", { size: size(b.bytes) }),
                b.held_bytes > 0 && t("held", { size: size(b.held_bytes) }),
              ]
                .filter(Boolean)
                .join(" · ")}
            </small>
          </>
        )}
      </div>
      <div className="ms-auto flex items-center gap-1 self-center">
        {b.status === "ready" && (
          <DisabledReason reason={busy ? why("going_back") : null}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRestore size={14} />}
              disabled={busy}
              onClick={onRestore}
            >
              {t("restore")}
            </Button>
          </DisabledReason>
        )}
        {!underWay(b) && (
          <Tooltip label={busy ? why("going_back") : t("delete")}>
            <ActionIcon
              variant="subtle"
              color="red"
              aria-label={t("delete")}
              loading={forget.isPending}
              disabled={busy}
              onClick={() => void remove()}
            >
              <IconTrash size={16} />
            </ActionIcon>
          </Tooltip>
        )}
      </div>
    </li>
  );
}
