"use client";

import { useFormatter, useTranslations } from "next-intl";
import type { ActivityGraph } from "@/lib/activityGraph";
import { statusColor } from "./status";
import { useToolTitle } from "@/lib/tools";

/** Every step in order, the accessible counterpart of the map. Helper steps are indented. */
export function Timeline({
  graph,
  selected,
  onSelect,
}: {
  graph: ActivityGraph;
  selected: string | null;
  onSelect: (stepIds: string[]) => void;
}) {
  const t = useTranslations("activity");
  const tr = useTranslations("run");
  const title = useToolTitle();
  const format = useFormatter();
  const helperIndex = new Map(graph.helpers.map((h, i) => [h.run.id, i + 1]));

  return (
    <ol
      className="m-0 flex max-h-[420px] list-none flex-col gap-2 overflow-y-auto p-0"
      aria-label={t("timelineLabel")}
    >
      {graph.steps.map((s) => {
        const helper = helperIndex.get(s.run_id);
        return (
          <li key={s.id} className={helper ? "ps-6" : undefined}>
            <button
              type="button"
              onClick={() => onSelect([s.id])}
              aria-pressed={selected === s.id}
              className="flex w-full items-start gap-3 rounded-xl border border-line bg-bg px-3 py-2 text-start hover:bg-surface aria-pressed:border-accent"
            >
              <span
                aria-hidden="true"
                className="mt-1.5 h-2 w-2 shrink-0 rounded-full"
                style={{ background: statusColor(s.status) }}
              />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="truncate text-sm text-ink">
                  {title(s.tool, s.title) || t(`kind.${s.kind}`)}
                </span>
                <span className="text-xs text-muted">
                  {helper ? `${t("helper", { n: helper })} · ` : ""}
                  {s.tool ?? t(`kind.${s.kind}`)} · {tr(`stepStatus.${s.status}`)} ·{" "}
                  <time dateTime={s.created_at}>
                    {format.dateTime(new Date(s.created_at), { timeStyle: "medium" })}
                  </time>
                </span>
              </span>
            </button>
          </li>
        );
      })}
    </ol>
  );
}
