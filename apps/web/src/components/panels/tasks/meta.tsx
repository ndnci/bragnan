"use client";

import type { Schemas } from "@bragnan/sdk";
import { Tooltip } from "@mantine/core";
import {
  IconBell,
  IconCircle,
  IconCircleCheck,
  IconCircleHalf2,
  IconCircleX,
  IconFlag,
  IconFlagOff,
  IconLock,
  IconRepeat,
  IconRobot,
  IconSubtask,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useTaskLabels } from "@/lib/api";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { InfoBadge, WordBadge } from "../../Explain";

export type Task = Schemas["TaskRow"];
export const STATUSES = ["todo", "in_progress", "done", "cancelled"] as const;
export const PRIORITY_COLORS = ["gray", "blue", "teal", "orange", "red"] as const;
export const COLORS = ["violet", "blue", "green", "amber", "red", "grey"] as const;

/** How often a task can come back (`crates/tasks/src/repeat.rs`). */
export const REPEATS = ["daily", "weekdays", "weekly", "biweekly", "monthly", "yearly"] as const;
export type Repeat = (typeof REPEATS)[number];

const STATUS_ICONS = {
  todo: IconCircle,
  in_progress: IconCircleHalf2,
  done: IconCircleCheck,
  cancelled: IconCircleX,
};

export function StatusIcon({ status }: { status: (typeof STATUSES)[number] }) {
  const Icon = STATUS_ICONS[status];
  return <Icon size={14} aria-hidden="true" />;
}

export function PriorityIcon({ priority }: { priority: number }) {
  if (!priority) return <IconFlagOff size={14} className="text-muted" aria-hidden="true" />;
  return (
    <IconFlag
      size={14}
      fill="currentColor"
      style={{ color: `var(--mantine-color-${PRIORITY_COLORS[priority]}-6)` }}
      aria-hidden="true"
    />
  );
}

/** Mantine colour for one of the task colour names. */
export function mantineColor(c: string) {
  return c === "amber" ? "yellow" : c === "grey" ? "gray" : c === "violet" ? "accent" : c;
}

/** Past due: an instant that has passed, or an all-day date before today (both in `tz`). */
export function isOverdue(task: Task, tz: string, now = new Date()) {
  if (!task.due_at || task.status === "done" || task.status === "cancelled") return false;
  if (task.due_has_time) return new Date(task.due_at) < now;
  return zonedParts(task.due_at, tz).date < zonedParts(now, tz).date;
}

export function DueLabel({ task }: { task: Task }) {
  const t = useTranslations("tasks");
  const format = useFormatter();
  const tz = useTimeZone();
  if (!task.due_at) return null;
  const due = new Date(task.due_at);
  const text = task.due_has_time
    ? format.dateTime(due, { dateStyle: "medium", timeStyle: "short", timeZone: tz })
    : format.dateTime(due, { dateStyle: "medium", timeZone: tz });
  const late = isOverdue(task, tz);
  return (
    <span className={late ? "font-medium text-[var(--mantine-color-red-6)]" : undefined}>
      {late ? t("overdue", { date: text }) : t("due", { date: text })}
    </span>
  );
}

const WORK_COLORS = {
  waiting: "gray",
  working: "accent",
  asking: "yellow",
  review: "green",
  failed: "red",
  stopped: "gray",
} as const;

/** Where Bragnan stands with a task it does by itself (ADR-0163). */
export function WorkBadge({ state }: { state: keyof typeof WORK_COLORS }) {
  const t = useTranslations("tasks.alone");
  return (
    <InfoBadge
      info={t(`about.${state === "waiting" ? "soon" : state}`)}
      size="xs"
      variant="light"
      color={WORK_COLORS[state]}
      leftSection={<IconRobot size={10} />}
      className="shrink-0"
    >
      {t(`states.${state}`)}
    </InfoBadge>
  );
}

/** Small facts under a task's title, in a fixed order. */
export function TaskMeta({ task }: { task: Task }) {
  const t = useTranslations("tasks");
  const labels = useTaskLabels();
  const own = (labels.data ?? []).filter((l) => task.label_ids.includes(l.id));
  return (
    <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
      <DueLabel task={task} />
      {task.repeat && (
        <span className="inline-flex items-center gap-1">
          <IconRepeat size={12} aria-hidden="true" />
          {t(`repeats.${task.repeat}`)}
        </span>
      )}
      {task.priority > 0 && (
        <InfoBadge info={t("priorityInfo")} size="xs" variant="light" color={PRIORITY_COLORS[task.priority]}>
          {t(`priorities.${task.priority}`)}
        </InfoBadge>
      )}
      {own.map((l) => (
        <WordBadge key={l.id} size="xs" variant="dot" color={mantineColor(l.color)}>
          {l.name}
        </WordBadge>
      ))}
      {task.blocked && (
        <InfoBadge
          info={t("blockedInfo")}
          size="xs"
          variant="light"
          color="yellow"
          leftSection={<IconLock size={10} />}
        >
          {t("blocked")}
        </InfoBadge>
      )}
      {task.subtasks_total > 0 && (
        <span className="inline-flex items-center gap-1">
          <IconSubtask size={12} aria-hidden="true" />
          {t("subtasksDone", { done: task.subtasks_done, total: task.subtasks_total })}
        </span>
      )}
      {task.has_reminder && (
        <Tooltip label={t("hasReminder")}>
          <IconBell size={12} aria-label={t("hasReminder")} />
        </Tooltip>
      )}
      {task.created_by_agent && (
        <Tooltip label={t("byAgent")}>
          <IconRobot size={12} aria-label={t("byAgent")} />
        </Tooltip>
      )}
      {task.assignee_agent &&
        (task.work ? <WorkBadge state={task.work} /> : <span>{t("assignedToAgent")}</span>)}
    </div>
  );
}
