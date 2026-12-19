"use client";

import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconListDetails,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerStop,
  IconSearch,
  IconTopologyStar3,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { isLive, type ActivityGraph, type ActivityRun } from "@/lib/activityGraph";
import {
  activityKeys,
  useActivityGraph,
  useActivityRuns,
  useBudgets,
  useCancelRun,
  usePauseRun,
  useResumeRun,
  type ActivityFilter,
} from "@/lib/api";
import { formatMoney } from "@/lib/money";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge } from "../Explain";
import { RunMap } from "./activity/RunMap";
import { statusColor } from "./activity/status";
import { StepInspector } from "./activity/StepInspector";
import { Timeline } from "./activity/Timeline";
import { useLiveRun } from "./activity/useLiveRun";
import { Empty, PanelSkeleton, useNotify, ListSkeleton } from "./ui";
import { usePanelPage, useScrollMemory } from "@/lib/scrollMemory";
import { usePanelRoute, useUi } from "@/lib/store";

type FilterValue = ActivityFilter | "all";

/** Activity (W-007): every run, live or past, with a map and a timeline of its steps. */
export default function ActivityPanel() {
  const t = useTranslations("activity");
  // Known at once (a panel is never drawn on the server): what opens first depends on it.
  const narrow = useMediaQuery("(max-width: 720px)", false, { getInitialValueInEffect: false });
  const [filter, setFilter] = useState<FilterValue>("all");
  const [q, setQ] = useState("");
  const [debounced] = useDebouncedValue(q.trim(), 250);
  const { run: asked } = usePanelRoute("activity");
  const go = useUi((s) => s.go);
  const setSelected = (run?: string) => go({ panel: "activity", run });
  const [pinned, setPinned] = useState<string | null>(null);
  const listBox = useScrollMemory<HTMLUListElement>(`activity/runs/${filter}`);
  const runs = useActivityRuns(filter === "all" ? null : filter, debounced);
  const list = runs.data?.pages.flat() ?? [];

  // Beside the list there is room for a run: the first one, rather than nothing. It stays the one
  // shown when newer runs come in above it.
  const first = list[0]?.id;
  if (!narrow && !asked && pinned === null && first) setPinned(first);
  const selected = asked ?? (narrow ? null : pinned);
  usePanelPage(1, selected ?? "list");

  const showList = !narrow || selected === null;
  const showDetail = !narrow || selected !== null;

  return (
    <div className="flex min-h-[520px] gap-5">
      {showList && (
        <div className={`flex min-w-0 flex-col gap-3 ${narrow ? "flex-1" : "w-[300px] shrink-0"}`}>
          <TextInput
            size="xs"
            label={t("search")}
            leftSection={<IconSearch size={14} aria-hidden="true" />}
            value={q}
            onChange={(e) => setQ(e.currentTarget.value)}
          />
          <SegmentedControl
            size="xs"
            fullWidth
            value={filter}
            onChange={(v) => setFilter(v as FilterValue)}
            aria-label={t("filter")}
            data={(["all", "active", "attention", "succeeded", "failed"] as const).map((f) => ({
              value: f,
              label: t(`filters.${f}`),
            }))}
          />
          {runs.isLoading ? (
            <ListSkeleton />
          ) : list.length === 0 ? (
            <Empty>{debounced || filter !== "all" ? t("noMatch") : t("empty")}</Empty>
          ) : (
            <ul
              ref={listBox}
              className="m-0 flex max-h-[560px] list-none flex-col gap-2 overflow-y-auto p-0"
              aria-label={t("runs")}
            >
              {list.map((r) => (
                <li key={r.id}>
                  <RunRow run={r} active={r.id === selected} onOpen={() => setSelected(r.id)} />
                </li>
              ))}
            </ul>
          )}
          {runs.hasNextPage && (
            <Button
              size="xs"
              variant="default"
              loading={runs.isFetchingNextPage}
              onClick={() => void runs.fetchNextPage()}
            >
              {t("more")}
            </Button>
          )}
        </div>
      )}
      {showDetail && (
        <div className={`flex min-w-0 flex-1 flex-col gap-4 ${narrow ? "" : "border-l border-line pl-5"}`}>
          {narrow && (
            <Button
              size="xs"
              variant="subtle"
              className="self-start"
              leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
              onClick={() => setSelected()}
            >
              {t("back")}
            </Button>
          )}
          {selected ? <RunDetail key={selected} id={selected} /> : <Empty>{t("pick")}</Empty>}
        </div>
      )}
    </div>
  );
}

function RunRow({ run, active, onOpen }: { run: ActivityRun; active: boolean; onOpen: () => void }) {
  const t = useTranslations("activity");
  const ago = useRelativeTime();
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-current={active ? "true" : undefined}
      className="flex w-full flex-col gap-1 rounded-xl border border-line bg-bg px-3 py-2 text-left hover:bg-surface aria-[current=true]:border-accent aria-[current=true]:bg-surface"
    >
      <span className="flex items-center gap-2">
        <span
          aria-hidden="true"
          className="h-2 w-2 shrink-0 rounded-full"
          style={{ background: statusColor(run.status) }}
        />
        <span className="min-w-0 flex-1 truncate text-sm text-ink">{run.title || t("untitled")}</span>
      </span>
      <span className="text-xs text-muted">
        {t(`status.${run.status}`)} · {t("steps", { count: run.steps })}
        {run.pending_approvals > 0 && <> · {t("approvals", { count: run.pending_approvals })}</>} ·{" "}
        <time dateTime={run.created_at}>{ago(run.created_at)}</time>
      </span>
    </button>
  );
}

function RunDetail({ id }: { id: string }) {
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
  const truncated = run.steps + g.helpers.reduce((n, h) => n + h.run.steps, 0) > g.steps.length;

  return (
    <>
      <RunHeader graph={g} currency={currency} />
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
    </>
  );
}

function RunHeader({ graph, currency }: { graph: ActivityGraph; currency: string | null }) {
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
  const running = run.status === "running" || run.status === "queued" || run.status === "waiting_user";

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <h3 className="m-0 break-words text-[15px] font-semibold">{run.title || t("untitled")}</h3>
          <p className="m-0 mt-1 flex flex-wrap items-center gap-x-2 text-xs text-muted">
            <span className="inline-flex items-center gap-1.5">
              <span
                aria-hidden="true"
                className="h-2 w-2 rounded-full"
                style={{ background: statusColor(run.status) }}
              />
              {t(`status.${run.status}`)}
            </span>
            <span>· {t(`trigger.${run.trigger}`)}</span>
            {run.model && <span>· {run.model}</span>}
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
                info={t(
                  `performanceInfo.${run.performance_reason === "code_helper" ? "code_helper" : "writes_code"}`,
                )}
                size="xs"
                variant="light"
                color="accent"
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
              <Button
                size="xs"
                variant="default"
                leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
                loading={resume.isPending}
                onClick={() => resume.mutate(run.id, after)}
              >
                {tr("resume")}
              </Button>
            ) : (
              running && (
                <DisabledReason reason={run.pause_requested ? tr("pauseRequested") : null}>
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
        <p
          className="m-0 rounded-xl border border-line bg-bg px-3 py-2 text-xs"
          style={{ color: "var(--danger)" }}
        >
          {run.error_message}
        </p>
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
      <ol className="m-0 flex flex-col gap-1 pl-5 text-xs">
        {plan.map((p, i) => (
          <li key={i}>
            {p.title} <span className="text-muted">· {tr(`planStatus.${p.status ?? "pending"}`)}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}
