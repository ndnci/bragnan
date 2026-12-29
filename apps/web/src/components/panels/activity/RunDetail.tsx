"use client";

import { modelFailure, providerSaid } from "@bragnan/client/modelTrouble";
import { Anchor, Button, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconListDetails,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerStop,
  IconTopologyStar3,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
import { isLive, type ActivityGraph, type ActivityStep } from "@/lib/activityGraph";
import {
  activityKeys,
  useActivityGraph,
  useBudgets,
  useCancelRun,
  usePauseRun,
  useResumeRun,
} from "@/lib/api";
import { openSubject } from "@/lib/store";
import { formatMoney } from "@bragnan/client/money";
import { OriginalError } from "../../run/ModelTrouble";
import { DisabledReason, InfoBadge, Explained } from "../../Explain";
import { ProfileIcon } from "../../ProfileSelect";
import { Empty, PanelSkeleton, useNotify } from "../ui";
import { RunMap } from "./RunMap";
import { statusColor } from "./status";
import { StepInspector } from "./StepInspector";
import { Timeline } from "./Timeline";
import { useLiveRun } from "./useLiveRun";

/** One the server has and this version does not know reads as writing code, the first there was. */
const performanceReason = (reason: string) =>
  reason === "code_helper" || reason === "stuck" ? reason : "writes_code";

/**
 * One run: what it was asked, its plan, and its steps as a map or in order. Shown by Activity,
 * and by a request's own details, which give `heading` (in place of the run's title), `children`
 * (what is told before the steps) and `list` (each action, under the map; the timeline is one).
 */
export function RunDetail({
  id,
  heading,
  list,
  children,
}: {
  id: string;
  heading?: ReactNode;
  list?: (steps: ActivityStep[], onSelect: (id: string) => void) => ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations("activity");
  const graph = useActivityGraph(id);
  const [picked, setPicked] = useState<string[]>([]);
  const [view, setView] = useState<"map" | "timeline">("map");
  const budgets = useBudgets();
  const currency = budgets.data?.currency ?? null;
  const run = graph.data?.run;
  useLiveRun(id, run ? isLive(run.status) : false);

  if (graph.isLoading) return <PanelSkeleton />;
  if (!graph.data || !run) return <Empty>{t("gone")}</Empty>;
  const g = graph.data;
  const pickedSteps = g.steps.filter((s) => picked.includes(s.id));
  const actions = g.steps.filter((s) => s.kind !== "model");
  const truncated = run.steps + g.helpers.reduce((n, h) => n + h.run.steps, 0) > g.steps.length;

  return (
    <>
      <RunHeader graph={g} currency={currency} heading={heading} />
      {children}
      <Plan graph={g} />
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedControl
          data-views
          size="xs"
          value={view}
          onChange={(v) => setView(v as "map" | "timeline")}
          aria-label={t("view")}
          data={[
            {
              value: "map",
              label: (
                <span className="inline-flex items-center gap-1">
                  <IconTopologyStar3 size={14} aria-hidden="true" />
                  {t("map")}
                </span>
              ),
            },
            {
              value: "timeline",
              label: (
                <span className="inline-flex items-center gap-1">
                  <IconListDetails size={14} aria-hidden="true" />
                  {t("timeline")}
                </span>
              ),
            },
          ]}
        />
        {truncated && <span className="text-xs text-muted">{t("truncated", { count: g.steps.length })}</span>}
      </div>
      {g.steps.length === 0 ? (
        <Empty>{t("noSteps")}</Empty>
      ) : view === "map" ? (
        <RunMap graph={g} selected={picked[0] ?? null} onSelect={setPicked} />
      ) : (
        <Timeline graph={g} selected={picked[0] ?? null} onSelect={setPicked} />
      )}
      {pickedSteps.length > 0 && (
        <StepInspector steps={pickedSteps} currency={currency} onClose={() => setPicked([])} />
      )}
      {view === "map" && actions.length > 0 && list?.(actions, (step) => setPicked([step]))}
    </>
  );
}

function RunHeader({
  graph,
  currency,
  heading,
}: {
  graph: ActivityGraph;
  currency: string | null;
  heading?: ReactNode;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("activity");
  const tr = useTranslations("run");
  const format = useFormatter();
  const notify = useNotify();
  const qc = useQueryClient();
  const pause = usePauseRun();
  const resume = useResumeRun();
  const cancel = useCancelRun();
  const run = graph.run;
  const after = {
    onSuccess: () => void qc.invalidateQueries({ queryKey: activityKeys.all }),
    onError: notify.error,
  };
  const tm = useTranslations("modelTrouble");
  const failure = modelFailure(run.error_code);
  const running = run.status === "running" || run.status === "queued" || run.status === "waiting_user";

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-[min(100%,260px)] flex-1">
          {heading ?? (
            <h3 className="m-0 break-words text-[15px] font-semibold">{run.title || t("untitled")}</h3>
          )}
          <p className="m-0 mt-1 flex flex-wrap items-center gap-x-2 text-xs text-muted">
            <span className="inline-flex items-center gap-1.5">
              <span
                aria-hidden="true"
                className="h-2 w-2 rounded-full"
                style={{ background: statusColor(run.status) }}
              />
              {t(`status.${run.status}`)}
            </span>
            {run.handed_by ? (
              <span>
                ·{" "}
                <Anchor
                  component="button"
                  type="button"
                  inherit
                  onClick={() => openSubject({ kind: "run", id: run.handed_by! })}
                >
                  {t("trigger.request")}
                </Anchor>
              </span>
            ) : (
              <span>· {t(`trigger.${run.trigger}`)}</span>
            )}
            {run.model && <span className="[overflow-wrap:anywhere]">· {run.model}</span>}
            {run.model_chosen_by && (
              <InfoBadge
                info={t(`chosenInfo.${run.model_chosen_by === "kept" ? "kept" : "message"}`)}
                size="xs"
                variant="light"
                color="accent"
              >
                {t("chosen")}
              </InfoBadge>
            )}
            {run.performance_reason && (
              <InfoBadge
                info={t(`performanceInfo.${performanceReason(run.performance_reason)}`)}
                size="xs"
                variant="light"
                color="accent"
                leftSection={<ProfileIcon profile="performance" size={11} />}
              >
                {t("performance")}
              </InfoBadge>
            )}
            {run.helpers > 0 && <span>· {t("helpers", { count: run.helpers })}</span>}
            {run.tokens > 0 && (
              <span>
                · {t("tokens", { count: run.tokens })}
                {currency && run.cost_micros > 0 && <> · {formatMoney(format, run.cost_micros, currency)}</>}
              </span>
            )}
            <span>
              ·{" "}
              <time dateTime={run.created_at}>
                {format.dateTime(new Date(run.created_at), { dateStyle: "medium", timeStyle: "short" })}
              </time>
            </span>
          </p>
        </div>
        {isLive(run.status) && (
          <div className="flex flex-wrap gap-2">
            {run.status === "paused" ? (
              <Explained info={tips(run.gives_way ? "run.resumeNow" : "run.resume")}>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
                  loading={resume.isPending}
                  onClick={() => resume.mutate(run.id, after)}
                >
                  {tr(run.gives_way ? "resumeNow" : "resume")}
                </Button>
              </Explained>
            ) : (
              running && (
                <DisabledReason
                  info={tips("run.pause")}
                  reason={run.pause_requested ? tr("pauseRequested") : null}
                >
                  <Button
                    size="xs"
                    variant="default"
                    leftSection={<IconPlayerPause size={14} aria-hidden="true" />}
                    disabled={run.pause_requested}
                    loading={pause.isPending}
                    onClick={() => pause.mutate(run.id, after)}
                  >
                    {run.pause_requested ? tr("pausing") : tr("pause")}
                  </Button>
                </DisabledReason>
              )
            )}
            <DisabledReason reason={run.cancel_requested ? t("stopRequested") : null}>
              <Button
                size="xs"
                variant="light"
                color="red"
                leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
                disabled={run.cancel_requested}
                loading={cancel.isPending}
                onClick={async () => {
                  if (await confirmAction({ message: t("confirmStop"), confirmLabel: t("stop") }))
                    cancel.mutate(run.id, after);
                }}
              >
                {t("stop")}
              </Button>
            </DisabledReason>
          </div>
        )}
      </div>
      {run.error_message && (
        <Alert color="red" variant="light" radius="lg">
          <div className="flex flex-col gap-1.5 text-xs [overflow-wrap:anywhere]">
            {failure ? (
              <>
                {tm(`failed.${failure}`)}
                {providerSaid(failure) && <OriginalError text={run.error_message} />}
              </>
            ) : (
              run.error_message
            )}
          </div>
        </Alert>
      )}
    </div>
  );
}

function Plan({ graph }: { graph: ActivityGraph }) {
  const tr = useTranslations("run");
  const plan = Array.isArray(graph.plan) ? (graph.plan as { title?: string; status?: string }[]) : [];
  if (plan.length === 0) return null;
  return (
    <section aria-label={tr("plan")} className="flex flex-col gap-2">
      <h4 className="m-0 text-xs font-semibold text-muted">{tr("plan")}</h4>
      <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-xs">
        {plan.map((p, i) => (
          <li key={i}>
            {p.title} <span className="text-muted">· {tr(`planStatus.${p.status ?? "pending"}`)}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}
