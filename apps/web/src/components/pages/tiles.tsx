"use client";

import { ActionIcon, Button, TextInput } from "@mantine/core";
import { IconArrowUp, IconCircleCheck, IconHandStop } from "@tabler/icons-react";
import { useFormatter, useLocale, useNow, useTranslations } from "next-intl";
import { useState } from "react";
import { can } from "@/lib/access";
import {
  useAgentReady,
  useApps,
  useAutomations,
  useCalendarAccounts,
  useCalendarEvents,
  useInboxCount,
  useMe,
  useStartRun,
  useSubjects,
  useTasks,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { subjectName } from "@/lib/subjects";
import { useRelativeTime } from "@/lib/time";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { Alert } from "../Alert";
import { DisabledReason } from "../Explain";
import { AppFrame } from "../panels/apps/AppFrame";
import { AppPageView } from "../panels/apps/AppPageView";
import { localized } from "../panels/apps/text";
import { describeTrigger } from "../panels/automations/describe";
import { TaskRows } from "../panels/tasks/TaskRows";
import { Empty, ListSkeleton, useNotify } from "../panels/ui";

/** Days ahead in the agenda. */
const DAYS = 7;
const DAY_MS = 86_400_000;
/** Lines of a list on a page: the whole list is on its own screen. */
const LINES = 25;

function Failed({ error }: { error: unknown }) {
  const tc = useTranslations();
  return <Alert color="red">{errorMessage(error, tc)}</Alert>;
}

/** Today and the days after, with what is in the calendars. */
export function AgendaTile() {
  const t = useTranslations("pages.agenda");
  const format = useFormatter();
  const tz = useTimeZone();
  const openSettings = useUi((s) => s.openSettings);
  const go = useUi((s) => s.go);
  const now = useNow({ updateInterval: 60_000 });
  const today = zonedParts(now, tz).date;
  const from = zonedToIso(today, "00:00", tz);
  const to = new Date(Date.parse(from) + DAYS * DAY_MS).toISOString();
  const accounts = useCalendarAccounts();
  const events = useCalendarEvents(from, to);
  if (accounts.data?.accounts.length === 0)
    return (
      <div className="flex flex-col items-start gap-2">
        <p className="m-0 text-sm text-muted">{t("none")}</p>
        <Button size="compact-sm" variant="light" onClick={() => openSettings("calendars")}>
          {t("connect")}
        </Button>
      </div>
    );
  if (events.isError && !events.data) return <Failed error={events.error} />;
  if (!events.data) return <ListSkeleton rows={3} />;
  // An event of the whole day has no zone: its day is the one that is written.
  const dayOf = (e: { all_day: boolean; start: string }) =>
    e.all_day ? e.start.slice(0, 10) : zonedParts(e.start, tz).date;
  const left = events.data.occurrences
    .filter((e) => e.all_day || new Date(e.end) > now)
    .sort((a, b) => dayOf(a).localeCompare(dayOf(b)) || a.start.localeCompare(b.start));
  if (left.length === 0) return <Empty>{t("free", { days: DAYS })}</Empty>;
  // One that began before today is under today.
  const days = new Map<string, typeof left>();
  for (const e of left) {
    const day = dayOf(e) < today ? today : dayOf(e);
    days.set(day, [...(days.get(day) ?? []), e]);
  }
  return (
    <div className="flex flex-col gap-3">
      {[...days].map(([day, list]) => (
        <section key={day}>
          <h3 className="m-0 mb-1 text-xs font-medium text-muted">
            {day === today
              ? t("today")
              : format.dateTime(new Date(`${day}T00:00:00Z`), {
                  weekday: "long",
                  day: "numeric",
                  month: "long",
                  timeZone: "UTC",
                })}
          </h3>
          <ul className="m-0 flex list-none flex-col gap-1 p-0">
            {list.map((e) => (
              <li key={`${e.event_id}/${e.start}`}>
                <button
                  type="button"
                  className="flex w-full cursor-pointer gap-3 rounded-lg px-2 py-1 text-start text-sm hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]"
                  onClick={() => go({ panel: "calendar", view: "day", date: day })}
                >
                  <span className="w-[52px] shrink-0 whitespace-nowrap tabular-nums text-accent">
                    {e.all_day
                      ? t("allDay")
                      : format.dateTime(new Date(e.start), { timeStyle: "short", timeZone: tz })}
                  </span>
                  <span className="min-w-0 flex-1 truncate" dir="auto">
                    {e.title}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/** What is to do, the closest day first. */
export function TasksTile() {
  const t = useTranslations("tasks");
  const openTask = useUi((s) => s.openTask);
  const tasks = useTasks({ place: "all", status: "todo,in_progress", sort: "due" });
  if (tasks.isError && !tasks.data) return <Failed error={tasks.error} />;
  if (!tasks.data) return <ListSkeleton rows={3} />;
  return <TaskRows tasks={tasks.data.slice(0, LINES)} onOpen={openTask} empty={t("empty")} />;
}

/** What waits for an answer, then what was not read. */
export function InboxTile() {
  const t = useTranslations("pages.inbox");
  const ti = useTranslations("inbox");
  const ago = useRelativeTime();
  const count = useInboxCount();
  const subjects = useSubjects(true);
  const setInboxOpen = useUi((s) => s.setInboxOpen);
  const openSubject = useUi((s) => s.openInboxSubject);
  if (subjects.isError && !subjects.data) return <Failed error={subjects.error} />;
  if (!subjects.data || !count.data) return <ListSkeleton rows={2} />;
  const waiting = count.data.pending_approvals + count.data.pending_proposals;
  const unread = subjects.data.filter((s) => s.unread > 0);
  if (waiting === 0 && unread.length === 0)
    return (
      <p className="m-0 flex items-center gap-2 text-sm text-muted">
        <IconCircleCheck size={18} className="shrink-0 text-accent" aria-hidden="true" />
        {t("nothing")}
      </p>
    );
  const row =
    "flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-start text-sm hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]";
  return (
    <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
      {waiting > 0 && (
        <li>
          <button type="button" className={`${row} font-medium`} onClick={() => setInboxOpen(true)}>
            <IconHandStop size={18} className="shrink-0 text-accent" aria-hidden="true" />
            {t("waiting", { count: waiting })}
          </button>
        </li>
      )}
      {unread.slice(0, LINES).map((s) => (
        <li key={s.id}>
          <button type="button" className={row} onClick={() => openSubject(s.id)}>
            <span className="min-w-0 flex-1">
              <span className="block truncate">{subjectName(s, (k) => ti(`subjects.${k}`))}</span>
              {s.last_at && <span className="block text-xs text-muted">{ago(s.last_at)}</span>}
            </span>
            <span
              className="min-w-[22px] rounded-full bg-[color-mix(in_srgb,var(--accent)_18%,transparent)] px-1.5 text-center text-[11px] font-semibold leading-[20px] text-accent"
              aria-label={ti("subjects.unreadCount", { count: s.unread })}
            >
              {s.unread > 99 ? "99+" : s.unread}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The automations that are on: what runs first is first. */
export function AutomationsTile() {
  const t = useTranslations("pages.automations");
  const ta = useTranslations("automations");
  const ago = useRelativeTime();
  const open = useUi((s) => s.openAutomation);
  const automations = useAutomations();
  if (automations.isError && !automations.data) return <Failed error={automations.error} />;
  if (!automations.data) return <ListSkeleton rows={3} />;
  const active = automations.data
    .filter((a) => a.status === "active")
    .sort((a, b) => (a.next_run_at ?? "9").localeCompare(b.next_run_at ?? "9"));
  if (active.length === 0) return <Empty>{t("none")}</Empty>;
  return (
    <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
      {active.slice(0, LINES).map((a) => (
        <li key={a.id}>
          <button
            type="button"
            className="block w-full cursor-pointer rounded-lg px-2 py-1.5 text-start text-sm hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]"
            onClick={() => open(a.id)}
          >
            <span className="block truncate" dir="auto">
              {a.name}
            </span>
            <span className="block truncate text-xs text-muted">
              {a.next_run_at
                ? t("next", { when: ago(a.next_run_at) })
                : describeTrigger(a, ta as unknown as Parameters<typeof describeTrigger>[1])}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The time where the person is, or somewhere else. */
export function ClockTile({ zone }: { zone?: string }) {
  const format = useFormatter();
  const mine = useTimeZone();
  const tz = zone ?? mine;
  const now = useNow({ updateInterval: 1_000 });
  return (
    <div className="page-clock">
      <time dateTime={now.toISOString()} suppressHydrationWarning>
        {format.dateTime(now, { timeStyle: "short", timeZone: tz })}
      </time>
      <span className="text-[13px] text-muted">
        {format.dateTime(now, { weekday: "long", day: "numeric", month: "long", timeZone: tz })}
      </span>
      {zone && <span className="text-xs text-accent">{zone.split("/").at(-1)!.replaceAll("_", " ")}</span>}
    </div>
  );
}

/** Asks Bragnan something: the answer is read on the home screen, as any other. */
export function AskTile() {
  const t = useTranslations("pages.ask");
  const role = useMe().data?.role;
  const agent = useAgentReady();
  const start = useStartRun();
  const openRequest = useUi((s) => s.openRequest);
  const notify = useNotify();
  const [text, setText] = useState("");
  const off = !can(role, "ask") ? t("roleOff") : !agent.ready && !agent.loading ? t("noModel") : null;
  const said = text.trim();
  return (
    <form
      className="flex h-full items-center"
      onSubmit={(e) => {
        e.preventDefault();
        if (!said || off || start.isPending) return;
        start.mutate(
          { text: said },
          {
            onSuccess: ({ run }) => {
              setText("");
              openRequest({ id: run.id, question: said, conversationId: run.conversation_id, fresh: true });
            },
            onError: notify.error,
          },
        );
      }}
    >
      <TextInput
        className="w-full"
        size="md"
        radius="lg"
        aria-label={t("label")}
        placeholder={t("placeholder")}
        maxLength={4000}
        value={text}
        onChange={(e) => setText(e.currentTarget.value)}
        rightSectionWidth={48}
        rightSection={
          <DisabledReason reason={off}>
            <ActionIcon
              type="submit"
              size={32}
              radius="md"
              aria-label={t("send")}
              loading={start.isPending}
              disabled={!!off || !said}
              data-reason-shown
            >
              <IconArrowUp size={18} aria-hidden="true" />
            </ActionIcon>
          </DisabledReason>
        }
      />
    </form>
  );
}

/** The screen of an installed app. */
export function AppTile({ appId }: { appId: string }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const apps = useApps();
  const app = apps.data?.apps.find((a) => a.app_id === appId);
  const version = app?.versions.find((v) => v.checksum === app.installed?.checksum);
  const name = app ? localized(app.name, locale) : appId;
  if (apps.isError && !apps.data) return <Failed error={apps.error} />;
  if (!apps.data) return <ListSkeleton rows={3} />;
  if (version?.has_page) return <AppPageView appId={appId} name={name} />;
  if (version?.ui_entry)
    return <AppFrame appId={appId} checksum={version.checksum} entry={version.ui_entry} title={name} />;
  return <Empty>{t("page.gone")}</Empty>;
}
