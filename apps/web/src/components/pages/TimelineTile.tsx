"use client";

import { UnstyledButton } from "@mantine/core";
import { IconChevronDown, IconChevronRight } from "@tabler/icons-react";
import { useFormatter, useLocale, useNow, useTranslations } from "next-intl";
import { useState } from "react";
import { addDays, utc } from "@bragnan/client/calendar";
import type { TileConfig } from "@bragnan/client/pages";
import {
  DAYS_AHEAD,
  DAYS_BEHIND,
  dayAway,
  daysOf,
  eventSteps,
  momentOf,
  ownSteps,
  rowsAsked,
  sharedSteps,
  stepColumns,
  type Step,
  type StepDay,
} from "@bragnan/client/timeline";
import { followed } from "@bragnan/client/values";
import { useCalendarEvents } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import type { Route } from "@/lib/routes";
import { useUi } from "@/lib/store";
import { useRows, useTable, type Condition, type Field, type Row, type TableDetail } from "@/lib/tables";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { Alert } from "../Alert";
import { useWords } from "../panels/tables/CellView";
import { configOf } from "../panels/tables/useView";
import { TileSkeleton } from "./Waiting";
import { useFill, usePageData } from "./data";

/** What happens, day after day: steps of its own, the days of the data of the page, the rows of a table, and the events of whoever
 *  looks at it (ADR-0288). */
export function TimelineTile({ config }: { config: TileConfig }) {
  return config.calendar ? <WithEvents config={config} /> : <Read config={config} />;
}

function Read({ config, events }: { config: TileConfig; events?: readonly Step[] }) {
  return config.table_id ? (
    <WithRows id={config.table_id} config={config} events={events} />
  ) : (
    <Timeline config={config} rows={events} />
  );
}

function WithEvents({ config }: { config: TileConfig }) {
  const tc = useTranslations();
  const tz = useTimeZone();
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const at = (days: number) => zonedToIso(addDays(today, days), "00:00", tz);
  const events = useCalendarEvents(at(config.coming ? 0 : -DAYS_BEHIND), at(DAYS_AHEAD + 1));
  if (events.isError && !events.data) return <Alert color="red">{errorMessage(events.error, tc)}</Alert>;
  if (!events.data) return <TileSkeleton kind="timeline" />;
  const steps = eventSteps(events.data.occurrences, today, (instant) => zonedParts(instant, tz));
  return <Read config={config} events={steps} />;
}

function WithRows({ id, config, events }: { id: string; config: TileConfig; events?: readonly Step[] }) {
  const tc = useTranslations();
  const t = useTranslations("pages.timeline");
  const td = useTranslations("pages.data");
  const { values } = usePageData();
  const table = useTable(id);
  if (table.isError && !table.data) return <Alert color="red">{errorMessage(table.error, tc)}</Alert>;
  if (!table.data) return <TileSkeleton kind="timeline" />;
  const read = stepColumns(config, table.data.fields);
  if (!read) return <Alert color="orange">{t("noDay")}</Alert>;
  const also = followed(config.where, values) as Condition[] | null;
  if (!also) return <p className="m-0 text-sm text-muted">{td("tableWaits")}</p>;
  return <Rows table={table.data} read={read} also={also} config={config} events={events} />;
}

function Rows({
  table,
  read,
  also,
  config,
  events = [],
}: {
  table: TableDetail;
  read: { day: Field; what: Field | undefined; note: Field | undefined };
  also: Condition[];
  config: TileConfig;
  events?: readonly Step[];
}) {
  const tc = useTranslations();
  const tt = useTranslations("tables");
  const words = useWords();
  const tz = useTimeZone();
  const { filter } = configOf(table.views.find((v) => v.id === config.view_id));
  const asked = rowsAsked(read.day.key, also);
  const query = ({ also: more, ...rest }: typeof asked.ahead) => ({
    ...rest,
    filter: { ...filter, also: more },
    offset: 0,
  });
  const ahead = useRows(table.id, query(asked.ahead));
  const behind = useRows(table.id, query(asked.behind), !config.coming);
  const failed = ahead.error ?? behind.error;
  if (failed && !ahead.data) return <Alert color="red">{errorMessage(failed, tc)}</Alert>;
  if (!ahead.data || (!behind.data && !config.coming)) return <TileSkeleton kind="timeline" />;
  const steps = [ahead.data, behind.data].flatMap((found) =>
    ((found?.rows ?? []) as Row[]).flatMap((r): Step[] => {
      const at = momentOf(r.cells[read.day.key], (instant) => zonedParts(instant, tz));
      const says = (f: Field | undefined) => (f ? words(f, r.cells[f.key], found?.labels) : "");
      const note = says(read.note);
      return at ? [{ ...at, row: r.id, text: says(read.what) || tt("untitled"), ...(note && { note }) }] : [];
    }),
  );
  return <Timeline config={config} rows={[...steps, ...events]} table={table.id} />;
}

/** The steps in their order. Without `table`, a row is only read. */
export function Timeline({
  config,
  rows = [],
  table,
}: {
  config: TileConfig;
  rows?: readonly Step[];
  table?: string;
}) {
  const t = useTranslations("pages.timeline");
  const tz = useTimeZone();
  const fill = useFill();
  const { values } = usePageData();
  const [open, setOpen] = useState(false);
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const { behind, ahead } = daysOf(
    [
      ...ownSteps(config.steps, fill.plain, (instant) => zonedParts(instant, tz)),
      ...sharedSteps(config.values, values),
      ...rows,
    ],
    today,
  );
  const past = config.coming ? [] : behind;
  if (past.length + ahead.length === 0)
    return <p className="m-0 text-sm text-muted">{t(config.coming ? "noneComing" : "none")}</p>;
  // What is behind is folded as long as something is to come.
  const folds = past.length > 0 && ahead.length > 0;
  const Chevron = open ? IconChevronDown : IconChevronRight;
  return (
    <div className="pt-1">
      {folds && (
        <UnstyledButton
          className="mb-3 flex items-center gap-1 text-[13px] text-muted hover:text-accent"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          <Chevron size={15} className="rtl:-scale-x-100" aria-hidden="true" />
          {t("behind", { count: past.reduce((n, d) => n + d.steps.length, 0) })}
        </UnstyledButton>
      )}
      <ol className="m-0 list-none p-0">
        {[...(!folds || open ? past : []), ...ahead].map((d) => (
          <Day key={d.day ?? ""} day={d} today={today} table={table} />
        ))}
      </ol>
    </div>
  );
}

function Day({ day: { day, steps }, today, table }: { day: StepDay; today: string; table?: string }) {
  const t = useTranslations("pages.timeline");
  const format = useFormatter();
  const locale = useLocale();
  const now = day === today;
  const past = day !== null && day < today;
  const timed = steps.some((s) => s.time);
  const dot = now ? "border-accent bg-accent" : past ? "border-line bg-surface" : "border-accent bg-surface";
  return (
    <li className="group relative pb-4 ps-6 last:pb-1" aria-current={now ? "date" : undefined}>
      <span
        aria-hidden="true"
        className="absolute -bottom-1.5 start-[5px] top-1.5 w-0.5 bg-line group-last:hidden"
      />
      <span aria-hidden="true" className={`absolute start-0 top-1 size-3 rounded-full border-2 ${dot}`} />
      <p className="m-0 flex flex-wrap items-baseline gap-x-2 text-[13px] leading-5">
        {day === null ? (
          <span className="text-muted">{t("noDate")}</span>
        ) : (
          <>
            <time
              dateTime={day}
              className={`font-semibold ${past ? "text-muted" : now ? "text-accent" : ""}`}
            >
              {format.dateTime(utc(day), {
                weekday: "short",
                day: "numeric",
                month: "short",
                ...(day.slice(0, 4) !== today.slice(0, 4) && { year: "numeric" }),
                timeZone: "UTC",
              })}
            </time>
            <span className="text-xs text-muted">{dayAway(locale, day, today)}</span>
          </>
        )}
      </p>
      <ul className={`m-0 mt-1 flex list-none flex-col gap-2 p-0 ${past ? "text-muted" : ""}`}>
        {steps.map((s, i) => (
          <li
            key={s.row ?? (s.event ? `${s.event}/${s.time}` : i)}
            className="flex items-baseline gap-2.5 text-sm"
          >
            {timed && (
              <span className="min-w-[5em] shrink-0 whitespace-nowrap text-[13px] tabular-nums text-muted">
                {s.time && (
                  <time dateTime={s.time}>
                    {format.dateTime(new Date(`2000-01-01T${s.time}:00Z`), {
                      timeStyle: "short",
                      timeZone: "UTC",
                    })}
                  </time>
                )}
              </span>
            )}
            <span className="min-w-0 flex-1 [overflow-wrap:anywhere]" dir="auto">
              {s.row && table ? (
                <Opens to={{ panel: "tables", table, row: s.row }} text={s.text} />
              ) : s.event && day ? (
                <Opens to={{ panel: "calendar", view: "day", date: day }} text={s.text} />
              ) : (
                s.text
              )}
              {s.note && (
                <span className="block whitespace-pre-line text-[13px] text-muted" dir="auto">
                  {s.note}
                </span>
              )}
            </span>
          </li>
        ))}
      </ul>
    </li>
  );
}

function Opens({ to, text }: { to: Route; text: string }) {
  const go = useUi((s) => s.go);
  return (
    <button type="button" className="cursor-pointer text-start hover:text-accent" onClick={() => go(to)}>
      {text}
    </button>
  );
}
