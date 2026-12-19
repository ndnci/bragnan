"use client";

import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import { IconArrowLeft, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import type { ActivityRun } from "@/lib/activityGraph";
import { useActivityRuns, type ActivityFilter } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { statusColor } from "./activity/status";
import { RunDetail } from "./activity/RunDetail";
import { Empty, ListSkeleton } from "./ui";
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
        <div className={`flex min-w-0 flex-1 flex-col gap-4 ${narrow ? "" : "border-s border-line ps-5"}`}>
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
      className="flex w-full flex-col gap-1 rounded-xl border border-line bg-bg px-3 py-2 text-start hover:bg-surface aria-[current=true]:border-accent aria-[current=true]:bg-surface"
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
