"use client";

import "./runDetail.css";
import { modelFailure, providerSaid } from "@bragnan/client/modelTrouble";
import { Anchor, Button, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconBrain,
  IconCalendarClock,
  IconCircleCheckFilled,
  IconCircleDashed,
  IconClockPlay,
  IconCoins,
  IconCpu,
  IconListDetails,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerStop,
  IconProgress,
  IconTopologyStar3,
  IconUsers,
  type Icon,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
import { isLive, type ActivityGraph, type ActivityStep } from "@/lib/activityGraph";
import {
  activityKeys,
  useActivityGraph,
  useBudgets,
  useCancelRun,
  usePauseRun,
  useResumeRun,
  useRunLimits,
} from "@/lib/api";
import { openSubject } from "@/lib/store";
import { formatMoney } from "@bragnan/client/money";
import { formatMinutes } from "@bragnan/client/requestLimits";
import { OriginalError } from "../../run/ModelTrouble";
import { DisabledReason, InfoBadge, Explained } from "../../Explain";
import { ProfileIcon } from "../../ProfileSelect";
import { Empty, PanelSkeleton, useNotify } from "../ui";
import { Part } from "./Part";
import { RunMap } from "./RunMap";
import { RunSources } from "./RunSources";
import { statusColor } from "./status";
import { StepInspector } from "./StepInspector";
import { Timeline } from "./Timeline";
import { useLiveRun } from "./useLiveRun";

/** One the server has and this version does not know reads as writing code, the first there was. */
const performanceReason = (reason: string) =>
  reason === "code_helper" || reason === "stuck" ? reason : "writes_code";

/**
 * One run, understood at a glance: on the left what was asked, how it went and what it used; on the right its steps
 * as a map or in order; under both, over the whole width, what can be long: its plan, its sources, each action.
 * Without room for two columns they follow one another. Shown by Activity, and by a request's own details, which
 * give `heading` (in place of the run's title), `children` (more to know on the left) and `list` (each action).
 */
export function RunDetail({
  id,
  heading,
  list,
  cost,
  children,
}: {
  id: string;
  heading?: ReactNode;
  list?: (steps: ActivityStep[], onSelect: (id: string) => void) => ReactNode;
  cost?: CostKnown;
  children?: ReactNode;
}) {
  const t = useTranslations("activity");
  const tr = useTranslations("run");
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

  const all = view === "map" && actions.length > 0 && list?.(actions, (step) => setPicked([step]));
  return (
    <div className="run-detail">
      <div className="run-detail-top">
        <div className="run-detail-side">
          <RunHeader graph={g} heading={heading} />
          <Facts graph={g} currency={currency} cost={cost} />
          {children}
        </div>
        <div className="run-detail-map">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <SegmentedControl
              data-views
              size="xs"
              value={view}
              onChange={(v) => setView(v as "map" | "timeline")}
              aria-label={t("view")}
              data={[
                { value: "map", label: <ViewName icon={IconTopologyStar3}>{t("map")}</ViewName> },
                { value: "timeline", label: <ViewName icon={IconListDetails}>{t("timeline")}</ViewName> },
              ]}
            />
            {truncated && (
              <span className="text-xs text-muted">{t("truncated", { count: g.steps.length })}</span>
            )}
          </div>
          {g.steps.length === 0 ? (
            <Empty>{t("noSteps")}</Empty>
          ) : view === "map" ? (
            <RunMap graph={g} selected={picked[0] ?? null} onSelect={setPicked} />
          ) : (
            <Timeline graph={g} selected={picked[0] ?? null} onSelect={setPicked} />
          )}
          {pickedSteps.length > 0 && (
            // Chosen from the list under the map, it may be out of sight.
            <InSight key={picked[0]}>
              <StepInspector steps={pickedSteps} currency={currency} onClose={() => setPicked([])} />
            </InSight>
          )}
        </div>
      </div>
      <Plan graph={g} />
      <RunSources runId={id} />
      {all && <Part title={tr("actions")}>{all}</Part>}
    </div>
  );
}

function ViewName({ icon: Sign, children }: { icon: Icon; children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-1">
      <Sign size={14} aria-hidden="true" />
      {children}
    </span>
  );
}

function InSight({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  // In braces: a recent browser gives a promise back, which React would call when this leaves the screen.
  useEffect(() => {
    void box.current?.scrollIntoView({ block: "nearest" });
  }, []);
  return <div ref={box}>{children}</div>;
}

/** What is known of the cost of a request besides its amount: by its own window, which follows it. */
export interface CostKnown {
  /** A model it used has no price here. */
  unknown: boolean;
  estimated: boolean;
}

interface Fact {
  key: string;
  icon: Icon;
  name: string;
  value: ReactNode;
  /** Less of it, under its value. */
  note?: ReactNode;
  /** How much of its limit is used, from 0 to 1. */
  used?: number;
  wide?: boolean;
}

/** The time it has worked so far, drawn again each second. */
function Since({ from }: { from: string }) {
  const t = useTranslations("activity");
  const format = useFormatter();
  const now = useNow({ updateInterval: 1000 });
  const seconds = Math.max(0, Math.round((now.getTime() - Date.parse(from)) / 1000));
  return seconds < 90 ? t("seconds", { seconds }) : formatMinutes(format, Math.round(seconds / 60));
}

/**
 * What it cost and used, each in its own place: the same ones for every request, so that the eye knows where to look.
 * What has a limit says so, and fills up while it works.
 */
function Facts({
  graph,
  currency,
  cost: known,
}: {
  graph: ActivityGraph;
  currency: string | null;
  cost?: CostKnown;
}) {
  const t = useTranslations("activity");
  const format = useFormatter();
  const run = graph.run;
  const live = isLive(run.status);
  const limits = useRunLimits(run.id, live).data;
  const of = (used: string, limit: string | null) => (limit ? t("ofLimit", { used, limit }) : used);
  const facts: Fact[] = [];

  const money = (micros: number) => (currency ? formatMoney(format, micros, currency) : null);
  const spent = Math.max(run.cost_micros, limits?.spent_micros ?? 0);
  const budget = limits?.budget_micros ?? null;
  const amount = money(spent);
  if (known?.unknown && spent === 0)
    facts.push({
      key: "cost",
      icon: IconCoins,
      name: t("fields.cost"),
      value: t("costUnknown"),
      note: t("costUnknownWhy"),
    });
  else if (amount && (spent > 0 || budget !== null || (known && run.tokens > 0)))
    facts.push({
      key: "cost",
      icon: IconCoins,
      name: t("fields.cost"),
      value: of(amount, budget !== null ? money(budget) : null),
      note: known?.unknown ? t("costPartly") : known?.estimated ? t("costEstimated") : undefined,
      used: budget ? spent / budget : undefined,
    });

  const minutes = limits?.time_limit_min ?? null;
  // What it worked: it may have waited for the person, or been stopped and taken up again the day after.
  const seconds = run.finished_at ? (limits?.worked_secs ?? null) : null;
  if (minutes !== null && limits)
    facts.push({
      key: "duration",
      icon: IconClockPlay,
      name: t("fields.worked"),
      value: of(formatMinutes(format, limits.worked_min), formatMinutes(format, minutes)),
      used: limits.worked_min / minutes,
    });
  else if (seconds)
    facts.push({
      key: "duration",
      icon: IconClockPlay,
      name: t("fields.duration"),
      value: seconds < 90 ? t("seconds", { seconds }) : formatMinutes(format, Math.round(seconds / 60)),
    });
  else if (live)
    facts.push({
      key: "duration",
      icon: IconClockPlay,
      name: t("fields.duration"),
      value: <Since from={run.created_at} />,
    });

  if (run.tokens > 0)
    facts.push({
      key: "usage",
      icon: IconBrain,
      name: t("fields.usage"),
      value: t("tokens", { count: format.number(run.tokens) }),
    });
  if (run.helpers > 0)
    facts.push({
      key: "helpers",
      icon: IconUsers,
      name: t("fields.helpers"),
      value: format.number(run.helpers),
    });
  facts.push({
    key: "asked",
    icon: IconCalendarClock,
    name: t("fields.asked"),
    value: (
      <time dateTime={run.created_at}>
        {format.dateTime(new Date(run.created_at), { dateStyle: "medium", timeStyle: "short" })}
      </time>
    ),
  });
  if (run.model)
    facts.push({ key: "model", icon: IconCpu, name: t("fields.model"), value: run.model, wide: true });
  return (
    <dl className="run-facts" data-testid="run-facts">
      {facts.map(({ key, icon: Sign, name, value, note, used, wide }) => (
        <div key={key} data-wide={wide || undefined} data-fact={key}>
          <dt>
            <Sign size={14} stroke={1.7} aria-hidden="true" />
            {name}
          </dt>
          <dd>
            {value}
            {note && <span className="run-fact-note">{note}</span>}
            {used !== undefined && (
              // Said in words above it.
              <span className="run-fact-bar" data-near={used >= 0.8 || undefined} aria-hidden="true">
                <span style={{ width: `${Math.min(100, Math.max(2, used * 100))}%` }} />
              </span>
            )}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function RunHeader({ graph, heading }: { graph: ActivityGraph; heading?: ReactNode }) {
  const t = useTranslations("activity");
  const tips = useTranslations("tips");
  const tr = useTranslations("run");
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
      {heading ?? <h3 className="m-0 break-words text-[15px] font-semibold">{run.title || t("untitled")}</h3>}
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 text-xs text-muted">
        <span className="run-state" style={{ "--state": statusColor(run.status) } as React.CSSProperties}>
          <span aria-hidden="true" />
          {t(`status.${run.status}`)}
        </span>
        {run.handed_by ? (
          <Anchor
            component="button"
            type="button"
            inherit
            onClick={() => openSubject({ kind: "run", id: run.handed_by! })}
          >
            {t("trigger.request")}
          </Anchor>
        ) : (
          <span>{t(`trigger.${run.trigger}`)}</span>
        )}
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

interface PlanStep {
  title?: string;
  about?: string;
  status?: string;
}
/** Its mark says where a step of the plan is; the words are read aloud, and shown when it is not done. */
const PLAN_MARKS: Record<string, { icon: Icon; color: string }> = {
  done: { icon: IconCircleCheckFilled, color: "text-ok" },
  in_progress: { icon: IconProgress, color: "text-accent" },
  pending: { icon: IconCircleDashed, color: "text-muted" },
};

function Plan({ graph }: { graph: ActivityGraph }) {
  const tr = useTranslations("run");
  const plan = Array.isArray(graph.plan) ? (graph.plan as PlanStep[]) : [];
  if (plan.length === 0) return null;
  return (
    <Part title={tr("plan")}>
      <ol className="run-plan">
        {plan.map((p, i) => {
          const status = p.status ?? "pending";
          const { icon: Mark, color } = PLAN_MARKS[status] ?? PLAN_MARKS.pending!;
          return (
            <li key={i}>
              <Mark size={16} className={color} aria-hidden="true" />
              <span className="min-w-0 flex-1 [overflow-wrap:anywhere]" dir="auto">
                <span className="font-medium">{p.title}</span>
                <span className={status === "done" ? "sr-only" : "text-xs text-muted"}>
                  {" · "}
                  {tr(`planStatus.${status}`)}
                </span>
                {p.about && <span className="block text-xs text-muted">{p.about}</span>}
              </span>
            </li>
          );
        })}
      </ol>
    </Part>
  );
}
