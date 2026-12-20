"use client";

import { IconCheckbox, IconRepeat, IconSquare } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { utc } from "@bragnan/client/calendar";
import { zonedParts } from "@/lib/zoned";
import { byDay, type Item } from "./layout";

/** Entries shown in a day before "+N more". */
const PER_DAY = 3;
/** Dots shown in a day of a compact month. */
const DOTS = 4;

/**
 * A month: whole weeks, each day with its events and tasks. On a phone (`compact`) a day shows
 * a dot per entry and opens as a day view, so the month fits the screen.
 */
export function MonthView({
  days,
  month,
  today,
  items,
  tz,
  compact = false,
  onOpen,
  onDay,
}: {
  days: string[];
  month: string;
  today: string;
  items: Item[];
  tz: string;
  compact?: boolean;
  onOpen: (item: Item) => void;
  onDay: (day: string) => void;
}) {
  const t = useTranslations("calendar");
  const format = useFormatter();
  const [expanded, setExpanded] = useState<string | null>(null);
  const map = byDay(items, tz);
  const weeks: string[][] = [];
  for (let i = 0; i < days.length; i += 7) weeks.push(days.slice(i, i + 7));
  const weekdays = weeks[0]!.map((d) => ({
    short: format.dateTime(utc(d), { weekday: "short", timeZone: "UTC" }),
    long: format.dateTime(utc(d), { weekday: "long", timeZone: "UTC" }),
  }));

  return (
    <div className="overflow-x-auto" tabIndex={0} role="region" aria-labelledby="calendar-title">
      <table
        aria-labelledby="calendar-title"
        className={`w-full table-fixed border-collapse ${compact ? "" : "min-w-[640px]"}`}
      >
        <thead>
          <tr>
            {weekdays.map((w) => (
              <th key={w.long} scope="col" abbr={w.long} className="pb-1 text-[11px] font-medium text-muted">
                {w.short}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weeks.map((week) => (
            <tr key={week[0]}>
              {week.map((day) => {
                const entries = map.get(day) ?? [];
                const open = expanded === day;
                const shown = open ? entries : entries.slice(0, PER_DAY);
                const outside = day.slice(0, 7) !== month;
                const dayLabel = format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" });
                if (compact)
                  return (
                    <td
                      key={day}
                      aria-current={day === today ? "date" : undefined}
                      className={`h-14 border border-line p-0 align-top ${outside ? "bg-bg/40 text-muted" : ""}`}
                    >
                      <button
                        type="button"
                        aria-label={t("openDayWith", { day: dayLabel, count: entries.length })}
                        onClick={() => onDay(day)}
                        className="flex h-full w-full flex-col items-center gap-1 p-1 hover:bg-surface"
                      >
                        <span
                          className={`inline-grid h-5 min-w-5 place-items-center rounded-full px-1 text-[11px] ${
                            day === today ? "bg-[var(--accent)] font-semibold text-[var(--bg)]" : ""
                          }`}
                        >
                          {Number(day.slice(8))}
                        </span>
                        <span aria-hidden="true" className="flex flex-wrap justify-center gap-[3px]">
                          {entries.slice(0, DOTS).map((item) => (
                            <span
                              key={item.key}
                              className={`h-1.5 w-1.5 rounded-full ${item.kind === "task" ? "border border-current" : ""}`}
                              style={item.kind === "event" ? { background: item.color } : undefined}
                            />
                          ))}
                        </span>
                      </button>
                    </td>
                  );
                return (
                  <td
                    key={day}
                    aria-current={day === today ? "date" : undefined}
                    className={`h-24 border border-line p-1 align-top ${outside ? "bg-bg/40 text-muted" : ""}`}
                  >
                    <button
                      type="button"
                      aria-label={t("openDay", { day: dayLabel })}
                      onClick={() => onDay(day)}
                      className={`mb-1 inline-grid h-5 min-w-5 place-items-center rounded-full px-1 text-[11px] hover:bg-surface ${
                        day === today
                          ? "bg-[var(--accent)] font-semibold text-[var(--bg)] hover:bg-[var(--accent)]"
                          : ""
                      }`}
                    >
                      {Number(day.slice(8))}
                    </button>
                    {entries.length > 0 && (
                      <ul aria-label={dayLabel} className="m-0 flex list-none flex-col gap-[2px] p-0">
                        {shown.map((item) => (
                          <li key={item.key} className="min-w-0">
                            <Entry item={item} tz={tz} onOpen={onOpen} />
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
  );
}

/** An all-day event: tinted with its calendar's colour, marked on its side. */
export function allDayStyle(color: string): React.CSSProperties {
  return {
    background: `color-mix(in srgb, ${color} 22%, transparent)`,
    borderInlineStart: `3px solid ${color}`,
    paddingInlineStart: 3,
  };
}

/** One line of a day: a coloured dot, the time and the title. */
export function Entry({ item, tz, onOpen }: { item: Item; tz: string; onOpen: (item: Item) => void }) {
  const t = useTranslations("calendar");
  const time = item.allDay ? null : zonedParts(new Date(item.start), tz).time;
  const label =
    item.kind === "task"
      ? t(item.done ? "taskDone" : "task", { title: item.title })
      : time
        ? t("eventAt", { title: item.title, time })
        : t("eventAllDay", { title: item.title });
  return (
    <button
      type="button"
      aria-label={label}
      onClick={() => onOpen(item)}
      className={`flex w-full min-w-0 items-center gap-1 rounded-md px-1 text-start text-[11px] hover:bg-surface ${
        item.done ? "text-muted line-through" : ""
      } ${item.tentative ? "opacity-70" : ""}`}
      style={item.allDay && item.kind === "event" ? allDayStyle(item.color) : undefined}
    >
      {item.kind === "task" ? (
        item.done ? (
          <IconCheckbox size={11} className="shrink-0" aria-hidden="true" />
        ) : (
          <IconSquare size={11} className="shrink-0" aria-hidden="true" />
        )
      ) : (
        !item.allDay && (
          <span
            aria-hidden="true"
            className="h-2 w-2 shrink-0 rounded-full"
            style={{ background: item.color }}
          />
        )
      )}
      {time && <span className="shrink-0 tabular-nums text-muted">{time}</span>}
      <span className="truncate">{item.title}</span>
      {item.recurring && <IconRepeat size={10} className="shrink-0 opacity-70" aria-hidden="true" />}
    </button>
  );
}
