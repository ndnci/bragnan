"use client";

import { IconRepeat } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { utc } from "@bragnan/client/calendar";
import { zonedParts } from "@/lib/zoned";
import { byDay, placeDay, type Item } from "./layout";
import { Entry } from "./MonthView";

/** Height of an hour, in pixels. */
const HOUR = 44;

/** A day or a week: all-day events and tasks on top, then the hours with the timed events. */
export function TimeGrid({
  days,
  today,
  items,
  tz,
  onOpen,
  onCreate,
}: {
  days: string[];
  today: string;
  items: Item[];
  tz: string;
  onOpen: (item: Item) => void;
  onCreate: (day: string, time: string) => void;
}) {
  const t = useTranslations("calendar");
  const format = useFormatter();
  const scroller = useRef<HTMLDivElement>(null);
  const map = byDay(items, tz);
  const [now, setNow] = useState(() => zonedParts(new Date(), tz));
  useEffect(() => {
    const id = window.setInterval(() => setNow(zonedParts(new Date(), tz)), 60_000);
    return () => window.clearInterval(id);
  }, [tz]);
  // Opens on the working day: an hour before now today, else 7:00.
  useEffect(() => {
    const hour = days.includes(today) ? Math.max(Number(now.time.slice(0, 2)) - 1, 0) : 7;
    scroller.current?.scrollTo({ top: hour * HOUR });
    // Only when the days change, not every minute.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [days.join(), today]);
  const hours = Array.from({ length: 24 }, (_, h) => h);
  const hourLabel = (h: number) =>
    format.dateTime(new Date(Date.UTC(2000, 0, 1, h)), { hour: "numeric", timeZone: "UTC" });
  const minWidth = days.length > 1 ? "min-w-[680px]" : "";
  const grid = { gridTemplateColumns: `3rem repeat(${days.length}, minmax(0, 1fr))` };

  return (
    <div
      className="overflow-x-auto rounded-xl border border-line"
      role="region"
      aria-labelledby="calendar-title"
      tabIndex={0}
    >
      <div className={minWidth}>
        <div className="grid overflow-y-hidden border-b border-line [scrollbar-gutter:stable]" style={grid}>
          <span />
          {days.map((day) => {
            const allDay = (map.get(day) ?? []).filter((i) => i.allDay);
            const label = format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" });
            return (
              <div
                key={day}
                className="min-w-0 border-s border-line p-1"
                aria-current={day === today ? "date" : undefined}
              >
                <div className="flex items-baseline gap-1 px-1 text-[11px] text-muted">
                  <span>{format.dateTime(utc(day), { weekday: "short", timeZone: "UTC" })}</span>
                  <span
                    className={`inline-grid h-5 min-w-5 place-items-center rounded-full px-1 text-[12px] ${
                      day === today ? "bg-[var(--accent)] font-semibold text-[var(--bg)]" : "text-[var(--fg)]"
                    }`}
                  >
                    {Number(day.slice(8))}
                  </span>
                </div>
                {allDay.length > 0 && (
                  <ul
                    aria-label={t("allDayOf", { day: label })}
                    className="m-0 mt-1 flex list-none flex-col gap-[2px] p-0"
                  >
                    {allDay.map((item) => (
                      <li key={item.key} className="min-w-0">
                        <Entry item={item} tz={tz} onOpen={onOpen} />
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
        </div>
        <div ref={scroller} className="max-h-[min(60vh,560px)] overflow-y-auto [scrollbar-gutter:stable]">
          <div className="relative grid" style={{ ...grid, height: 24 * HOUR }}>
            <div aria-hidden="true">
              {hours.map((h) => (
                <div key={h} className="relative text-end text-[10px] text-muted" style={{ height: HOUR }}>
                  {h > 0 && <span className="absolute -top-[7px] end-1.5">{hourLabel(h)}</span>}
                </div>
              ))}
            </div>
            {days.map((day) => {
              const placed = placeDay(map.get(day) ?? [], day, tz);
              const label = format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" });
              const nowTop =
                day === now.date
                  ? (Number(now.time.slice(0, 2)) * 60 + Number(now.time.slice(3))) * (HOUR / 60)
                  : null;
              return (
                <div key={day} className="relative border-s border-line">
                  {/* A click on an empty hour starts an event there; the New button does it by keyboard. */}
                  {hours.map((h) => (
                    <div
                      key={h}
                      aria-hidden="true"
                      onClick={() => onCreate(day, `${String(h).padStart(2, "0")}:00`)}
                      className="cursor-pointer border-t border-line/60 hover:bg-surface/60"
                      style={{ height: HOUR }}
                    />
                  ))}
                  {nowTop !== null && (
                    <div
                      aria-hidden="true"
                      className="pointer-events-none absolute inset-x-0 z-10"
                      style={{ top: nowTop }}
                    >
                      <div className="h-[2px] bg-red-500" />
                    </div>
                  )}
                  <ul aria-label={label} className="m-0 list-none p-0">
                    {placed.map((p) => {
                      const start = zonedParts(new Date(p.item.start), tz).time;
                      const end = zonedParts(new Date(p.item.end), tz).time;
                      const short = p.bottom - p.top < 45;
                      return (
                        <li
                          key={p.item.key}
                          className="absolute px-[2px]"
                          style={{
                            top: (p.top * HOUR) / 60,
                            height: ((p.bottom - p.top) * HOUR) / 60,
                            insetInlineStart: `${(p.column * 100) / p.columns}%`,
                            width: `${100 / p.columns}%`,
                          }}
                        >
                          <button
                            type="button"
                            onClick={() => onOpen(p.item)}
                            aria-label={t("eventFromTo", { title: p.item.title, start, end })}
                            className={`flex h-full w-full min-w-0 flex-col overflow-hidden rounded-md px-1.5 py-0.5 text-start text-[11px] leading-tight hover:brightness-110 ${
                              p.item.tentative ? "border border-dashed" : ""
                            }`}
                            style={{
                              background: `color-mix(in srgb, ${p.item.color} 26%, var(--bg))`,
                              boxShadow: `inset 3px 0 0 ${p.item.color}`,
                              borderColor: p.item.color,
                            }}
                          >
                            <span
                              className={`flex min-w-0 items-center gap-1 font-medium ${short ? "" : ""}`}
                            >
                              <span className="truncate">{p.item.title}</span>
                              {p.item.recurring && (
                                <IconRepeat size={10} className="shrink-0 opacity-70" aria-hidden="true" />
                              )}
                            </span>
                            {!short && (
                              <span className="truncate tabular-nums text-muted">
                                {start}–{end}
                                {p.item.location ? ` · ${p.item.location}` : ""}
                              </span>
                            )}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
