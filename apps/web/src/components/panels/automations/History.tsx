"use client";

import { Terminal } from "@/components/Terminal";
import { Button } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAutomationRunAction,
  useAutomationRuns,
  useBudgets,
  useMe,
  useSetAutomationPastLimits,
  type Automation,
  type AutomationRun,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { formatMoney } from "@bragnan/client/money";
import { Explained, InfoBadge } from "../../Explain";
import { FormModal } from "../../FormModal";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";
import { RepairRun } from "./Ask";

const COLORS: Record<AutomationRun["status"], string> = {
  queued: "gray",
  running: "blue",
  succeeded: "green",
  failed: "red",
  skipped: "yellow",
  cancelled: "gray",
};

/** The end of a work that was put off, or what a program found, which waits for its time: no longer once it was asked for now. */
const waits = (r: AutomationRun) =>
  r.trigger === "later" && r.status === "queued" && Date.parse(r.scheduled_for) > Date.now();

/** The last runs of an automation: when, why, outcome and cost, with retry and cancel. */
export function RunHistory({ automation: a }: { automation: Automation }) {
  const t = useTranslations("automations.history");
  const tips = useTranslations("tips");
  const stopped = useTranslations("run.stoppedAt");
  const format = useFormatter();
  const notify = useNotify();
  const runs = useAutomationRuns(a.id);
  const budgets = useBudgets();
  const act = useAutomationRunAction();
  const past = useSetAutomationPastLimits();
  const go = useUi((s) => s.go);
  const most = useMe().data?.go_on_alone_most ?? 0;
  const stops = (a.action_config as { past_limits?: boolean }).past_limits === false;
  const currency = budgets.data?.currency ?? "EUR";
  // A script run's output, read in a window of its own.
  const [log, setLog] = useState<AutomationRun | null>(null);

  return (
    <Card
      id="automation-history"
      title={t("title")}
      intro={
        a.monthly_budget_micros != null
          ? t("spent", {
              spent: formatMoney(format, a.spent_micros, currency),
              budget: formatMoney(format, a.monthly_budget_micros, currency),
            })
          : undefined
      }
    >
      {!runs.data ? (
        <ListSkeleton />
      ) : runs.data.length === 0 ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {runs.data.map((r) => (
            <li
              key={r.id}
              className="flex flex-col gap-1.5 rounded-xl border border-line bg-surface px-3 py-2.5 text-xs"
            >
              <div className="flex items-start justify-between gap-2">
                <span className="flex min-w-0 flex-col">
                  <b className="font-medium">
                    {format.dateTime(new Date(r.scheduled_for), {
                      dateStyle: "medium",
                      timeStyle: "short",
                      timeZone: a.timezone,
                    })}
                  </b>
                  <span className="flex flex-wrap gap-x-3 text-muted">
                    <span>
                      {t("cause")} <span className="text-ink">{t(`causes.${r.trigger}`)}</span>
                    </span>
                    {r.cost_micros > 0 && (
                      <span>
                        {t("cost")}{" "}
                        <span className="text-ink">{formatMoney(format, r.cost_micros, currency)}</span>
                      </span>
                    )}
                  </span>
                </span>
                <InfoBadge
                  info={t(waits(r) ? "putOffInfo" : `statusesInfo.${r.status}`)}
                  size="xs"
                  className="shrink-0"
                  variant="light"
                  // Done, but stopped at a limit before its end.
                  color={r.status === "succeeded" && r.error_code ? "yellow" : COLORS[r.status]}
                >
                  {waits(r) ? t("putOff") : t(`statuses.${r.status}`)}
                </InfoBadge>
              </div>
              {r.note && <span className="line-clamp-4 whitespace-pre-line text-ink">{r.note}</span>}
              {waits(r) && !r.note && <span className="text-ink">{t("putOffFound")}</span>}
              {/* "Nothing new" would deny what the button below shows. */}
              {r.ending &&
                !(r.ending === "nothing" && r.used_run_id) &&
                r.status !== "failed" &&
                r.status !== "queued" &&
                r.status !== "skipped" && <span className="text-muted">{t(`endings.${r.ending}`)}</span>}
              {r.error_code && (r.status !== "cancelled" || r.error_code === "not_approved") && (
                <span className="text-muted">
                  {t.has(`errors.${r.error_code}`)
                    ? t(`errors.${r.error_code}`)
                    : stopped.has(r.error_code)
                      ? stopped(r.error_code)
                      : t("errors.failed")}
                </span>
              )}
              <div className="flex flex-wrap items-center gap-1.5 empty:hidden">
                {r.status === "failed" && <RepairRun automation={a} run={r} />}
                {/* A limit stopped it before its end: what it found is in its request. */}
                {r.status === "succeeded" && r.error_code && r.run_id && (
                  <Explained info={tips("openStopped")}>
                    <Button
                      size="compact-xs"
                      variant="light"
                      onClick={() => go({ panel: null, request: r.run_id! })}
                    >
                      {t("openRequest")}
                    </Button>
                  </Explained>
                )}
                {r.status === "succeeded" && r.error_code && stops && most > 0 && (
                  <Explained info={tips("goPast")}>
                    <Button
                      size="compact-xs"
                      variant="default"
                      loading={past.isPending}
                      onClick={() =>
                        past.mutate(
                          { id: a.id, on: true },
                          { onSuccess: () => notify.saved(), onError: notify.error },
                        )
                      }
                    >
                      {t("goPast")}
                    </Button>
                  </Explained>
                )}
                {waits(r) && (
                  <Explained info={tips("startPutOff")}>
                    <Button
                      size="compact-xs"
                      variant="light"
                      loading={act.isPending}
                      onClick={() => act.mutate({ runId: r.id, action: "now" }, { onError: notify.error })}
                    >
                      {t("startNow")}
                    </Button>
                  </Explained>
                )}
                {(r.status === "queued" || r.status === "running") && (
                  <Button
                    size="compact-xs"
                    variant="default"
                    loading={act.isPending}
                    onClick={() => act.mutate({ runId: r.id, action: "cancel" }, { onError: notify.error })}
                  >
                    {t("cancel")}
                  </Button>
                )}
                {(r.status === "failed" || r.status === "skipped" || r.status === "cancelled") &&
                  // What it found waits for its turn, on a line of its own.
                  !(r.status === "skipped" && r.ending === "wake") &&
                  a.status === "active" && (
                    <Button
                      size="compact-xs"
                      variant="default"
                      loading={act.isPending}
                      onClick={() => act.mutate({ runId: r.id, action: "retry" }, { onError: notify.error })}
                    >
                      {t("retry")}
                    </Button>
                  )}
                {r.used_run_id && (
                  <Explained info={tips("openUsed")}>
                    <Button
                      size="compact-xs"
                      variant="subtle"
                      onClick={() => go({ panel: null, request: r.used_run_id! })}
                    >
                      {t("openUsed")}
                    </Button>
                  </Explained>
                )}
                {r.log && (
                  <Button size="compact-xs" variant="subtle" onClick={() => setLog(r)}>
                    {t("log")}
                  </Button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
      <FormModal
        opened={log !== null}
        onClose={() => setLog(null)}
        title={
          log
            ? t("logTitle", {
                when: format.dateTime(new Date(log.scheduled_for), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: a.timezone,
                }),
              })
            : ""
        }
      >
        <Terminal title={t("log")} text={log?.log ?? ""} tall />
      </FormModal>
    </Card>
  );
}
