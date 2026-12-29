"use client";

import { Button, Table } from "@mantine/core";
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
        <Table.ScrollContainer minWidth={560}>
          <Table verticalSpacing={6} horizontalSpacing="xs" fz="xs">
            <Table.Thead>
              <Table.Tr>
                <Table.Th>{t("when")}</Table.Th>
                <Table.Th>{t("cause")}</Table.Th>
                <Table.Th>{t("status")}</Table.Th>
                <Table.Th>{t("cost")}</Table.Th>
                <Table.Th>
                  <span className="sr-only">{t("actions")}</span>
                </Table.Th>
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {runs.data.map((r) => (
                <Table.Tr key={r.id}>
                  <Table.Td>
                    {format.dateTime(new Date(r.scheduled_for), {
                      dateStyle: "medium",
                      timeStyle: "short",
                      timeZone: a.timezone,
                    })}
                  </Table.Td>
                  <Table.Td>{t(`causes.${r.trigger}`)}</Table.Td>
                  <Table.Td>
                    <span className="flex flex-wrap items-center gap-2">
                      <InfoBadge
                        info={t(`statusesInfo.${r.status}`)}
                        size="xs"
                        variant="light"
                        color={COLORS[r.status]}
                      >
                        {t(`statuses.${r.status}`)}
                      </InfoBadge>
                      {r.ending && r.status !== "failed" && (
                        <span className="text-muted">{t(`endings.${r.ending}`)}</span>
                      )}
                      {r.error_code && (r.status !== "cancelled" || r.error_code === "not_approved") && (
                        <span className="text-muted">
                          {t.has(`errors.${r.error_code}`)
                            ? t(`errors.${r.error_code}`)
                            : stopped.has(r.error_code)
                              ? stopped(r.error_code)
                              : t("errors.failed")}
                        </span>
                      )}
                      {r.log && (
                        <Button size="compact-xs" variant="subtle" onClick={() => setLog(r)}>
                          {t("log")}
                        </Button>
                      )}
                    </span>
                  </Table.Td>
                  <Table.Td>
                    {r.cost_micros > 0 ? formatMoney(format, r.cost_micros, currency) : "—"}
                  </Table.Td>
                  <Table.Td>
                    <span className="flex flex-wrap items-center justify-end gap-1">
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
                      {(r.status === "queued" || r.status === "running") && (
                        <Button
                          size="compact-xs"
                          variant="default"
                          loading={act.isPending}
                          onClick={() =>
                            act.mutate({ runId: r.id, action: "cancel" }, { onError: notify.error })
                          }
                        >
                          {t("cancel")}
                        </Button>
                      )}
                      {(r.status === "failed" || r.status === "skipped" || r.status === "cancelled") &&
                        a.status === "active" && (
                          <Button
                            size="compact-xs"
                            variant="default"
                            loading={act.isPending}
                            onClick={() =>
                              act.mutate({ runId: r.id, action: "retry" }, { onError: notify.error })
                            }
                          >
                            {t("retry")}
                          </Button>
                        )}
                    </span>
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        </Table.ScrollContainer>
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
        <pre className="m-0 max-h-[60vh] overflow-auto whitespace-pre-wrap rounded-xl border border-line bg-surface p-3 text-xs">
          {log?.log}
        </pre>
      </FormModal>
    </Card>
  );
}
