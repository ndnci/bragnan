"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight, IconRepeat } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { useAutomationCalendar, useTasks, type TaskQuery } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { addDays, addMonths, utc, weeksOf, weekStartOf } from "@bragnan/client/calendar";
import { DisabledReason } from "../../Explain";
import { isOverdue, type Task } from "./meta";

/** Entries shown in a day before "+N more". */
const PER_DAY = 3;

type Entry =
  | { kind: "task"; key: string; task: Task }
  | { kind: "automation"; key: string; id: string; name: string; time: string; count: number };

/** A month of tasks by due date, with the planned runs of automations (T-001, T-002). */
export function Calendar({ base, onOpen }: { base: TaskQuery; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks.calendar");
  const format = useFormatter();
  const locale = useLocale();
  const tz = useTimeZone();
  const openAutomation = useUi((s) => s.openAutomation);
  const today = zonedParts(new Date(), tz).date;
  const [month, setMonth] = useState(today.slice(0, 7));
  const [expanded, setExpanded] = useState<string | null>(null);
  const weekStart = weekStartOf(locale);
  const weeks = weeksOf(month, weekStart);
  const first = weeks[0]![0]!;
  const last = weeks[weeks.length - 1]![6]!;
  const from = zonedToIso(first, "00:00", tz);
  const to = zonedToIso(addDays(last, 1), "00:00", tz);
  const tasks = useTasks({
    ...base,
    review: false,
    status: "todo,in_progress,done",
    sort: "due",
    due_after: from,
    due_before: to,
  });
  const planned = useAutomationCalendar(from, to);

  const byDay = new Map<string, Entry[]>();
  const add = (day: string, e: Entry) => byDay.set(day, [...(byDay.get(day) ?? []), e]);
  for (const task of tasks.data ?? []) {
    if (task.due_at) add(zonedParts(task.due_at, tz).date, { kind: "task", key: task.id, task });
  }
  // One entry per automation and day: an hourly schedule shows its first time and a count.
  for (const o of planned.data?.occurrences ?? []) {
    const { date, time } = zonedParts(o.at, tz);
    const same = byDay.get(date)?.find((e) => e.kind === "automation" && e.id === o.automation_id) as
      Extract<Entry, { kind: "automation" }> | undefined;
    if (same) same.count += 1;
    else
      add(date, {
        kind: "automation",
        key: `${o.automation_id}-${date}`,
        id: o.automation_id,
        name: o.name,
        time,
        count: 1,
      });
  }

  const monthLabel = format.dateTime(utc(`${month}-01`), { month: "long", year: "numeric", timeZone: "UTC" });
  const weekdays = weeks[0]!.map((d) => ({
    short: format.dateTime(utc(d), { weekday: "short", timeZone: "UTC" }),
    long: format.dateTime(utc(d), { weekday: "long", timeZone: "UTC" }),
  }));

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Tooltip label={t("previous")}>
          <ActionIcon
            variant="default"
            aria-label={t("previous")}
            onClick={() => setMonth(addMonths(month, -1))}
          >
            <IconChevronLeft size={16} />
          </ActionIcon>
        </Tooltip>
        <h3
          id="calendar-month"
          className="m-0 min-w-[10rem] text-center text-sm font-semibold first-letter:uppercase"
        >
          {monthLabel}
        </h3>
        <Tooltip label={t("next")}>
          <ActionIcon variant="default" aria-label={t("next")} onClick={() => setMonth(addMonths(month, 1))}>
            <IconChevronRight size={16} />
          </ActionIcon>
        </Tooltip>
        <DisabledReason reason={month === today.slice(0, 7) ? t("todayShown") : null}>
          <Button
            size="compact-xs"
            variant="default"
            disabled={month === today.slice(0, 7)}
            onClick={() => setMonth(today.slice(0, 7))}
          >
            {t("today")}
          </Button>
        </DisabledReason>
      </div>
      <div className="overflow-x-auto" tabIndex={0} role="region" aria-labelledby="calendar-month">
        <table aria-labelledby="calendar-month" className="w-full min-w-[640px] table-fixed border-collapse">
          <thead>
            <tr>
              {weekdays.map((w) => (
                <th
                  key={w.long}
                  scope="col"
                  abbr={w.long}
                  className="pb-1 text-[11px] font-medium text-muted"
                >
                  {w.short}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {weeks.map((week) => (
              <tr key={week[0]}>
                {week.map((day) => {
                  const entries = byDay.get(day) ?? [];
                  const open = expanded === day;
                  const shown = open ? entries : entries.slice(0, PER_DAY);
                  const outside = day.slice(0, 7) !== month;
                  const dayLabel = format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" });
                  return (
                    <td
                      key={day}
                      aria-current={day === today ? "date" : undefined}
                      className={`h-24 border border-line p-1 align-top ${outside ? "bg-bg/40 text-muted" : ""}`}
                    >
                      <span
                        className={`mb-1 inline-grid h-5 min-w-5 place-items-center rounded-full px-1 text-[11px] ${
                          day === today ? "bg-[var(--accent)] font-semibold text-[var(--bg)]" : ""
                        }`}
                      >
                        {Number(day.slice(8))}
                      </span>
                      {entries.length > 0 && (
                        <ul aria-label={dayLabel} className="m-0 flex list-none flex-col gap-[2px] p-0">
                          {shown.map((e) => (
                            <li key={e.key} className="min-w-0">
                              {e.kind === "task" ? (
                                <TaskEntry task={e.task} tz={tz} onOpen={onOpen} />
                              ) : (
                                <button
                                  type="button"
                                  aria-label={t("automation", { name: e.name, time: e.time, count: e.count })}
                                  onClick={() => openAutomation(e.id)}
                                  className="flex w-full min-w-0 items-center gap-1 truncate rounded-md bg-[var(--accent)]/15 px-1 text-start text-[11px]"
                                >
                                  <IconRepeat size={11} className="shrink-0" aria-hidden="true" />
                                  <span className="truncate">
                                    {e.time} {e.name}
                                    {e.count > 1 && ` ×${e.count}`}
                                  </span>
                                </button>
                              )}
                            </li>
                          ))}
                        </ul>
                      )}
                      {entries.length > PER_DAY && (
                        <button
                          type="button"
                          aria-expanded={open}
                          className="text-[11px] text-muted underline"
                          onClick={() => setExpanded(open ? null : day)}
                        >
                          {open ? t("less") : t("more", { count: entries.length - PER_DAY })}
                        </button>
                      )}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {planned.data?.truncated && <p className="m-0 text-xs text-muted">{t("truncated")}</p>}
    </div>
  );
}

function TaskEntry({ task, tz, onOpen }: { task: Task; tz: string; onOpen: (id: string) => void }) {
  const done = task.status === "done";
  const late = isOverdue(task, tz);
  return (
    <button
      type="button"
      onClick={() => onOpen(task.id)}
      className={`block w-full truncate rounded-md border border-line px-1 text-start text-[11px] ${
        done ? "text-muted line-through" : late ? "text-[var(--mantine-color-red-6)]" : ""
      }`}
    >
      {task.title}
    </button>
  );
}
