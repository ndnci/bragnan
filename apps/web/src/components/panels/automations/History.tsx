"use client";

import { Button, Table } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import {
  useAutomationRunAction,
  useAutomationRuns,
  useBudgets,
  type Automation,
  type AutomationRun,
} from "@/lib/api";
import { formatMoney } from "@/lib/money";
import { InfoBadge } from "../../Explain";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";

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
  const format = useFormatter();
  const notify = useNotify();
  const runs = useAutomationRuns(a.id);
  const budgets = useBudgets();
  const act = useAutomationRunAction();
  const currency = budgets.data?.currency ?? "EUR";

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
                      {r.error_code && r.status !== "cancelled" && (
                        <span className="text-muted">
                          {t.has(`errors.${r.error_code}`) ? t(`errors.${r.error_code}`) : r.error_code}
                        </span>
                      )}
                    </span>
                  </Table.Td>
                  <Table.Td>
                    {r.cost_micros > 0 ? formatMoney(format, r.cost_micros, currency) : "—"}
                  </Table.Td>
                  <Table.Td className="text-right">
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
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        </Table.ScrollContainer>
      )}
    </Card>
  );
}
