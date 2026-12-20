"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useAccounts, useAuditActions, useAuditLog, type AuditFilter } from "@/lib/api";
import { actionLabel, detailLines, entryTitle, type AuditTranslate } from "@/lib/audit";
import { InfoBadge } from "../Explain";
import { Card, Empty, ListSkeleton } from "./ui";
import { Select } from "../Select";

type AuditRecord = Schemas["AuditRecord"];

const OUTCOMES = ["success", "failure", "denied"] as const;
const PERIODS = { day: 1, week: 7, month: 30 } as const;
type Period = keyof typeof PERIODS;

/**
 * Administration → Audit log: who did what and when on this instance, newest first, by pages.
 * Details say how something was done, never what a person wrote or keeps.
 */
export function AuditLog() {
  const t = useTranslations("audit");
  const accounts = useAccounts();
  const actions = useAuditActions();
  const [action, setAction] = useState<string | null>(null);
  const [actor, setActor] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<string | null>(null);
  const [period, setPeriod] = useState<Period | null>(null);
  const [since] = useState(() => Date.now());
  const filter: AuditFilter = {
    action: action ?? undefined,
    actor_id: actor ?? undefined,
    outcome: outcome ?? undefined,
    since: period ? new Date(since - PERIODS[period] * 86_400_000).toISOString() : undefined,
  };
  const log = useAuditLog(filter);
  const entries = log.data?.pages.flatMap((p) => p.entries) ?? [];
  return (
    <Card id="audit-title" title={t("title")} intro={t("intro")}>
      <div className="grid gap-3 sm:grid-cols-4" role="group" aria-label={t("filters")}>
        <Select
          label={t("action")}
          placeholder={t("all")}
          clearable
          data={(actions.data ?? [])
            .map((a) => ({ value: a, label: actionLabel(t as AuditTranslate, a) }))
            .sort((a, b) => a.label.localeCompare(b.label))}
          value={action}
          onChange={setAction}
        />
        <Select
          label={t("person")}
          placeholder={t("everyone")}
          clearable
          data={(accounts.data ?? []).map((a) => ({ value: a.id, label: a.display_name }))}
          value={actor}
          onChange={setActor}
        />
        <Select
          label={t("outcome")}
          placeholder={t("all")}
          clearable
          data={OUTCOMES.map((o) => ({ value: o, label: t(`outcomes.${o}`) }))}
          value={outcome}
          onChange={setOutcome}
        />
        <Select
          label={t("period")}
          placeholder={t("anyTime")}
          clearable
          data={(Object.keys(PERIODS) as Period[]).map((p) => ({ value: p, label: t(`periods.${p}`) }))}
          value={period}
          onChange={(v) => setPeriod(v as Period | null)}
        />
      </div>
      {!log.data ? (
        <ListSkeleton />
      ) : entries.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <>
          <ol className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("entries")}>
            {entries.map((e) => (
              <Entry key={e.id} entry={e} />
            ))}
          </ol>
          {log.hasNextPage && (
            <Button
              variant="default"
              size="compact-sm"
              className="self-center"
              loading={log.isFetchingNextPage}
              onClick={() => void log.fetchNextPage()}
            >
              {t("more")}
            </Button>
          )}
        </>
      )}
    </Card>
  );
}

function Entry({ entry: e }: { entry: AuditRecord }) {
  const t = useTranslations("audit");
  const tp = useTranslations("people");
  const tRoles = useTranslations("roles");
  const format = useFormatter();
  const tr = t as AuditTranslate;
  const details = detailLines(tr, e.details as { [key: string]: unknown }, e.subject_name, (r) =>
    // The role of an account on the instance, or of a member in a space.
    e.action === "admin.user.role_changed" && tRoles.has(`names.${r}`)
      ? tRoles(`names.${r}`)
      : tp.has(`roles.${r}`)
        ? tp(`roles.${r}`)
        : r,
  );
  const who = e.actor_name ?? (e.actor_type === "user" ? t("formerAccount") : t(`actors.${e.actor_type}`));
  return (
    <li className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-medium">{entryTitle(tr, e.action, e.target_name)}</span>
        {e.outcome !== "success" && (
          <InfoBadge
            info={t(`outcomesInfo.${e.outcome}`)}
            size="xs"
            variant="light"
            color={e.outcome === "denied" ? "red" : "yellow"}
          >
            {t(`outcomes.${e.outcome}`)}
          </InfoBadge>
        )}
        <span className="ms-auto text-xs text-muted">
          {format.dateTime(new Date(e.at), { dateStyle: "medium", timeStyle: "medium" })}
        </span>
      </div>
      <p className="m-0 text-xs text-muted">
        {t("by", { who })}
        {e.ip && ` · ${e.ip}`}
      </p>
      {details.length > 0 && <p className="m-0 break-words text-xs text-muted">{details.join(" · ")}</p>}
    </li>
  );
}
