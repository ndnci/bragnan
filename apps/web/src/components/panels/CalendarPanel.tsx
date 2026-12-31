"use client";

import { ActionIcon, Button, Checkbox, SegmentedControl, Tooltip } from "@mantine/core";
import { Popover } from "@/components/Popover";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconCalendarEvent,
  IconCalendarMonth,
  IconCalendarWeek,
  IconChevronLeft,
  IconChevronRight,
  IconPlus,
  IconSettings,
  IconStack2,
  IconVideo,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import {
  useCalendarAccounts,
  useCalendarEvents,
  useTasks,
  useUpdateCalendar,
  type CalendarInfo,
} from "@/lib/api";
import { useOffered } from "@/lib/access";
import { usePanelPage } from "@/lib/scrollMemory";
import { addDays, utc, weekStartOf } from "@bragnan/client/calendar";
import { useUi, usePanelRoute } from "@/lib/store";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { DisabledReason } from "../Explain";
import { Calls } from "./calendar/Calls";
import { EventForm, type Draft } from "./calendar/EventForm";
import { colorOf, daysOf, step, type Item, type View } from "./calendar/layout";
import { MonthView } from "./calendar/MonthView";
import { TimeGrid } from "./calendar/TimeGrid";
import { useNotify } from "./ui";

/** Calendar (ADR-0071): its views, and the calls Bragnan joins (ADR-0222) where the instance has them. */
export default function CalendarPanel() {
  const { view } = usePanelRoute("calendar");
  return view === "calls" ? <CallsView /> : <Events chosen={view} />;
}

function CallsView() {
  usePanelPage(1, "calls");
  return (
    <div className="flex flex-col gap-3">
      <div className="flex justify-end">
        <Views view="calls" />
      </div>
      <Calls />
    </div>
  );
}

const VIEWS = {
  day: IconCalendarEvent,
  week: IconCalendarWeek,
  month: IconCalendarMonth,
  calls: IconVideo,
} as const;

function Views({ view, date }: { view: View | "calls"; date?: string }) {
  const t = useTranslations("calendar");
  const go = useUi((s) => s.go);
  const joins = useOffered("join_calls");
  const shown = (["day", "week", "month", "calls"] as const).filter(
    (v) => v !== "calls" || joins || view === "calls",
  );
  return (
    <SegmentedControl
      data-views
      size="xs"
      value={view}
      onChange={(v) => {
        const to = v as View | "calls";
        go({ panel: "calendar", view: to, date: to === "calls" ? undefined : date });
      }}
      aria-label={t("view")}
      data={shown.map((v) => {
        const Icon = VIEWS[v];
        return {
          value: v,
          label: (
            <span className="inline-flex items-center gap-1">
              <Icon size={14} aria-hidden="true" />
              {t(`views.${v}`)}
            </span>
          ),
        };
      })}
    />
  );
}

/** Day, week and month views of the shown calendars and of tasks due. */
function Events({ chosen }: { chosen?: View }) {
  const t = useTranslations("calendar");
  const format = useFormatter();
  const locale = useLocale();
  const tz = useTimeZone();
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  const openTask = useUi((s) => s.openTask);
  const openSettings = useUi((s) => s.openSettings);
  const today = zonedParts(new Date(), tz).date;
  const { date } = usePanelRoute("calendar");
  const go = useUi((s) => s.go);
  // A phone shows a day at a time until the person picks another view.
  const view: View = chosen ?? (narrow ? "day" : "week");
  usePanelPage(1, view);
  const anchor = date ?? today;
  const show = (v: View, day: string, how?: { replace: boolean }) =>
    go({ panel: "calendar", view: v, date: day === today ? undefined : day }, how);
  // Turning the pages of the calendar is one step of the browser's history, not one per page.
  const setAnchor = (day: string) => show(view, day, { replace: true });
  const [draft, setDraft] = useState<Draft | null>(null);
  const weekStart = weekStartOf(locale);
  const days = daysOf(view, anchor, weekStart);
  const from = zonedToIso(days[0]!, "00:00", tz);
  const to = zonedToIso(addDays(days[days.length - 1]!, 1), "00:00", tz);

  const accounts = useCalendarAccounts();
  const events = useCalendarEvents(from, to);
  const tasks = useTasks({
    place: "all",
    review: false,
    status: "todo,in_progress,done",
    sort: "due",
    due_after: from,
    due_before: to,
  });
  const calendars = useMemo(() => accounts.data?.calendars ?? [], [accounts.data]);

  const items: Item[] = useMemo(() => {
    const out: Item[] = [];
    for (const o of events.data?.occurrences ?? []) {
      if (o.status === "cancelled") continue;
      out.push({
        key: `${o.event_id}-${o.start}`,
        kind: "event",
        id: o.event_id,
        title: o.title || t("untitled"),
        allDay: o.all_day,
        start: Date.parse(o.start),
        end: Date.parse(o.end),
        startDate: o.start_date ?? undefined,
        endDate: o.end_date ?? undefined,
        color: colorOf(calendars, o.calendar_id),
        calendarId: o.calendar_id,
        writable: o.writable,
        recurring: o.recurring,
        tentative: o.status === "tentative",
        location: o.location,
      });
    }
    for (const task of tasks.data ?? []) {
      if (!task.due_at) continue;
      const at = Date.parse(task.due_at);
      const date = zonedParts(task.due_at, tz).date;
      out.push({
        key: `task-${task.id}`,
        kind: "task",
        id: task.id,
        title: task.title,
        allDay: true,
        start: at,
        end: at,
        startDate: date,
        endDate: addDays(date, 1),
        color: "var(--muted)",
        writable: true,
        recurring: false,
        tentative: false,
        done: task.status === "done",
      });
    }
    return out;
  }, [events.data, tasks.data, calendars, tz, t]);

  const writable = calendars.filter((c) => c.writable);
  const open = (item: Item) => {
    if (item.kind === "task") openTask(item.id);
    else setDraft({ eventId: item.id });
  };
  const create = (day: string, time?: string) =>
    setDraft({ day, time: time ?? nextHour(day === today ? zonedParts(new Date(), tz).time : "08:00") });

  const title =
    view === "month"
      ? format.dateTime(utc(`${anchor.slice(0, 7)}-01`), { month: "long", year: "numeric", timeZone: "UTC" })
      : view === "week"
        ? format.dateTimeRange(utc(days[0]!), utc(days[6]!), {
            day: "numeric",
            month: "short",
            year: "numeric",
            timeZone: "UTC",
          })
        : format.dateTime(utc(anchor), { dateStyle: narrow ? "medium" : "full", timeZone: "UTC" });
  const showsToday = days.includes(today) && (view !== "month" || anchor.slice(0, 7) === today.slice(0, 7));

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2" data-place-acts="screen">
        <Tooltip label={t(`previous.${view}`)}>
          <ActionIcon
            variant="default"
            aria-label={t(`previous.${view}`)}
            onClick={() => setAnchor(step(view, anchor, -1))}
          >
            <IconChevronLeft size={16} />
          </ActionIcon>
        </Tooltip>
        <Tooltip label={t(`next.${view}`)}>
          <ActionIcon
            variant="default"
            aria-label={t(`next.${view}`)}
            onClick={() => setAnchor(step(view, anchor, 1))}
          >
            <IconChevronRight size={16} />
          </ActionIcon>
        </Tooltip>
        <DisabledReason reason={showsToday ? t("todayShown") : null}>
          <Button size="compact-sm" variant="default" disabled={showsToday} onClick={() => setAnchor(today)}>
            {t("today")}
          </Button>
        </DisabledReason>
        <h3
          id="calendar-title"
          className="m-0 min-w-[8.5rem] flex-1 truncate text-sm font-semibold [&:not(:lang(ka))]:first-letter:uppercase"
          aria-live="polite"
        >
          {title}
        </h3>
        <Views view={view} date={date} />
        <Shown calendars={calendars} />
        <DisabledReason reason={accounts.data && writable.length === 0 ? t("noWritable") : null}>
          <Button
            size="compact-sm"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            disabled={!accounts.data || writable.length === 0}
            onClick={() =>
              create(view === "month" && !showsToday ? anchor : days.includes(today) ? today : days[0]!)
            }
          >
            {t("new")}
          </Button>
        </DisabledReason>
      </div>

      {view === "month" ? (
        <MonthView
          days={days}
          month={anchor.slice(0, 7)}
          today={today}
          items={items}
          tz={tz}
          compact={narrow}
          onOpen={open}
          onDay={(day) => show("day", day)}
        />
      ) : (
        <TimeGrid days={days} today={today} items={items} tz={tz} onOpen={open} onCreate={create} />
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
        <span>
          {events.data?.cut ? t("cut") : t("zone", { zone: tz })}
          {events.isError && ` · ${t("loadFailed")}`}
        </span>
        <Button
          size="compact-xs"
          variant="subtle"
          leftSection={<IconSettings size={12} aria-hidden="true" />}
          onClick={() => openSettings("calendars")}
        >
          {t("manage")}
        </Button>
      </div>

      {draft && (
        <EventForm
          key={draft.eventId ?? `${draft.day}-${draft.time}`}
          draft={draft}
          calendars={calendars}
          accounts={accounts.data?.accounts ?? []}
          tz={tz}
          onClose={() => setDraft(null)}
        />
      )}
    </div>
  );
}

/** The next whole hour after `time` (`HH:MM`), at most 23:00. */
function nextHour(time: string): string {
  const h = Math.min(Number(time.slice(0, 2)) + 1, 23);
  return `${String(h).padStart(2, "0")}:00`;
}

/** Which calendars are shown: a list of checkboxes in a popover. */
function Shown({ calendars }: { calendars: CalendarInfo[] }) {
  const t = useTranslations("calendar");
  const update = useUpdateCalendar();
  const notify = useNotify();
  const [opened, setOpened] = useState(false);
  const hidden = calendars.filter((c) => !c.shown).length;
  return (
    <Popover opened={opened} onChange={setOpened} position="bottom-end" shadow="md" withinPortal trapFocus>
      <Popover.Target>
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconStack2 size={14} aria-hidden="true" />}
          onClick={() => setOpened((o) => !o)}
          aria-label={hidden ? t("calendarsHidden", { count: hidden }) : t("calendars")}
        >
          {t("calendars")}
          {hidden > 0 && <span className="ms-1 text-muted">{t("hiddenCount", { count: hidden })}</span>}
        </Button>
      </Popover.Target>
      <Popover.Dropdown>
        <fieldset className="m-0 flex max-w-[280px] flex-col gap-2 border-0 p-0">
          <legend className="mb-2 text-xs font-semibold">{t("shownTitle")}</legend>
          {calendars.map((c) => (
            <Checkbox
              key={c.id}
              size="xs"
              label={c.name}
              checked={c.shown}
              color={colorOf(calendars, c.id)}
              onChange={(e) =>
                update.mutate({ id: c.id, shown: e.currentTarget.checked }, { onError: notify.error })
              }
            />
          ))}
        </fieldset>
      </Popover.Dropdown>
    </Popover>
  );
}
