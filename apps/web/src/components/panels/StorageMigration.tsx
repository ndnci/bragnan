"use client";

import { Button, Progress } from "@mantine/core";
import { IconArrowsExchange } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction, type ConfirmOptions } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import { DisabledReason, Explained } from "@/components/Explain";
import {
  useMigrationAction,
  usePreviewStorageMigration,
  useStartStorageMigration,
  useStorageMigrations,
  type StorageBackend,
  type StorageMigration,
} from "@/lib/api";
import { rich } from "@/lib/rich";
import { InfoBadge } from "../Explain";
import { formatBytes } from "./files/format";
import { Card, Empty, useNotify, ListSkeleton } from "./ui";
import { Select } from "../Select";

const OPEN = new Set(["copying", "ready", "switched", "failed"]);

/** Administration → File storage → Move files (S-004): copy, verify, switch, then delete the old copies. */
export function StorageMigration({ backends }: { backends: StorageBackend[] }) {
  const t = useTranslations("storage.migration");
  const migrations = useStorageMigrations();
  const open = migrations.data?.find((m) => OPEN.has(m.status));
  const past = migrations.data?.filter((m) => !OPEN.has(m.status)) ?? [];
  const name = (id: string) => {
    const b = backends.find((x) => x.id === id);
    return b ? (b.kind === "local" ? t("local") : b.label) : t("removed");
  };

  return (
    <Card id="storage-migration" title={t("title")} intro={t("intro")}>
      {!migrations.data ? (
        <ListSkeleton />
      ) : open ? (
        <Current migration={open} name={name} />
      ) : (
        <Plan backends={backends} />
      )}
      {past.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("history")}>
          {past.map((m) => (
            <Past key={m.id} migration={m} name={name} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Plan({ backends }: { backends: StorageBackend[] }) {
  const tips = useTranslations("tips");
  const t = useTranslations("storage.migration");
  const notify = useNotify();
  const preview = usePreviewStorageMigration();
  const start = useStartStorageMigration();
  const withFiles = backends.filter((b) => b.objects > 0);
  const [source, setSource] = useState<string | null>(withFiles[0]?.id ?? null);
  const [target, setTarget] = useState<string | null>(null);
  const label = (b: StorageBackend) => (b.kind === "local" ? t("local") : b.label);
  const targets = backends.filter((b) => b.id !== source && (b.kind === "local" || b.last_test_ok === true));

  if (backends.length < 2) return <Empty>{t("needTwo")}</Empty>;
  const req = source && target ? { source_id: source, target_id: target } : null;

  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          label={t("from")}
          data={withFiles.map((b) => ({ value: b.id, label: `${label(b)} · ${formatBytes(b.bytes)}` }))}
          value={source}
          onChange={(v) => {
            setSource(v);
            setTarget(null);
            preview.reset();
          }}
          allowDeselect={false}
          placeholder={t("nothingToMove")}
        />
        <Select
          label={t("to")}
          description={t("toHelp")}
          data={targets.map((b) => ({ value: b.id, label: label(b) }))}
          value={target}
          onChange={(v) => {
            setTarget(v);
            preview.reset();
          }}
          allowDeselect={false}
        />
      </div>
      {preview.data && (
        <p className="m-0 rounded-xl border border-line bg-surface px-3 py-2 text-sm" role="status">
          {t("previewResult", { count: preview.data.objects, size: formatBytes(preview.data.bytes) })}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <DisabledReason info={tips("storage.preview")} reason={req ? null : t("needsBoth")}>
          <Button
            variant="default"
            disabled={!req}
            loading={preview.isPending}
            onClick={() => req && preview.mutate(req, { onError: notify.error })}
          >
            {t("preview")}
          </Button>
        </DisabledReason>
        <DisabledReason
          reason={
            !req
              ? t("needsBoth")
              : !preview.data
                ? t("needsPreview")
                : preview.data.objects === 0
                  ? t("nothingToMove")
                  : null
          }
        >
          <Button
            leftSection={<IconArrowsExchange size={14} aria-hidden="true" />}
            disabled={!req || !preview.data || preview.data.objects === 0}
            loading={start.isPending}
            onClick={async () => {
              if (!req) return;
              const asked = { message: t("startConfirm"), confirmLabel: t("start"), danger: false };
              if (await confirmAction(asked)) start.mutate(req, { onError: notify.error });
            }}
          >
            {t("start")}
          </Button>
        </DisabledReason>
      </div>
    </div>
  );
}

function Current({ migration: m, name }: { migration: StorageMigration; name: (id: string) => string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("storage.migration");
  const notify = useNotify();
  const act = useMigrationAction();
  const pct = m.total_objects ? (m.copied_objects / m.total_objects) * 100 : 100;
  const run = async (
    action: "switch" | "retry" | "cancel" | "rollback" | "delete_source",
    confirm?: ConfirmOptions,
  ) => {
    if (confirm && !(await confirmAction(confirm))) return;
    act.mutate({ id: m.id, action }, { onError: notify.error });
  };
  return (
    <div
      className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3"
      aria-label={t("current")}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-sm">
          {t.rich("route", { ...rich, from: name(m.source_id), to: name(m.target_id) })}
        </span>
        <InfoBadge
          info={t(`statusInfo.${m.status}`)}
          size="sm"
          variant="light"
          color={m.status === "failed" ? "red" : "accent"}
        >
          {t(`status.${m.status}`)}
        </InfoBadge>
      </div>
      <Progress value={pct} color={m.status === "failed" ? "red" : "accent"} aria-label={t("progress")} />
      <span className="text-xs text-muted">
        {t("copied", {
          done: m.copied_objects,
          total: m.total_objects,
          size: formatBytes(m.copied_bytes),
          totalSize: formatBytes(m.total_bytes),
        })}
        {m.failed_objects > 0 && ` · ${t("failedCount", { count: m.failed_objects })}`}
      </span>
      {m.last_error && m.status === "failed" && <Notice>{m.last_error}</Notice>}
      <p className="m-0 text-xs text-muted">{t(`explain.${m.status}`)}</p>
      <div className="flex flex-wrap justify-end gap-2">
        {m.status === "failed" && (
          <Button size="compact-sm" variant="default" loading={act.isPending} onClick={() => run("retry")}>
            {t("retry")}
          </Button>
        )}
        {(m.status === "copying" || m.status === "ready" || m.status === "failed") && (
          <Button
            size="compact-sm"
            variant="subtle"
            color="gray"
            loading={act.isPending}
            onClick={() => run("cancel", { message: t("cancelConfirm"), confirmLabel: t("cancelMove") })}
          >
            {t("cancel")}
          </Button>
        )}
        {m.status === "ready" && (
          <Explained info={tips("storage.switch")}>
            <Button
              size="compact-sm"
              loading={act.isPending}
              onClick={() =>
                run("switch", { message: t("switchConfirm"), confirmLabel: t("switch"), danger: false })
              }
            >
              {t("switch")}
            </Button>
          </Explained>
        )}
        {m.status === "switched" && (
          <>
            <Explained info={tips("storage.rollback")}>
              <Button
                size="compact-sm"
                variant="default"
                loading={act.isPending}
                onClick={() =>
                  run("rollback", { message: t("rollbackConfirm"), confirmLabel: t("rollback") })
                }
              >
                {t("rollback")}
              </Button>
            </Explained>
            <Explained info={tips("storage.deleteSource")}>
              <Button
                size="compact-sm"
                color="red"
                loading={act.isPending}
                onClick={() =>
                  run("delete_source", {
                    message: t("deleteSourceConfirm", { name: name(m.source_id) }),
                    confirmLabel: t("deleteSource"),
                  })
                }
              >
                {t("deleteSource")}
              </Button>
            </Explained>
          </>
        )}
      </div>
    </div>
  );
}

function Past({ migration: m, name }: { migration: StorageMigration; name: (id: string) => string }) {
  const t = useTranslations("storage.migration");
  const format = useFormatter();
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-xs text-muted">
      <span className="words">
        {t.rich("route", { ...rich, from: name(m.source_id), to: name(m.target_id) })} ·{" "}
        {format.dateTime(new Date(m.finished_at ?? m.updated_at), {
          dateStyle: "medium",
          timeStyle: "short",
        })}{" "}
        · {t("objects", { count: m.total_objects, size: formatBytes(m.total_bytes) })}
      </span>
      <InfoBadge info={t(`statusInfo.${m.status}`)} size="xs" variant="light" color="gray">
        {t(`status.${m.status}`)}
      </InfoBadge>
    </li>
  );
}
