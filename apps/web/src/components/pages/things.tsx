"use client";

import { ActionIcon, Button, Progress, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconAlarm,
  IconCake,
  IconChevronLeft,
  IconChevronRight,
  IconHeartbeat,
  IconMail,
  IconMoon,
  IconScale,
  IconShoe,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useNow, useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { addMonths, utc, weekStartOf, weeksOf } from "@bragnan/client/calendar";
import { figure, localDay, MEASURES, type Measure } from "@bragnan/client/health";
import { isOver, lastRun } from "@bragnan/client/goals";
import { formatMoney } from "@bragnan/client/money";
import { daysTo } from "@bragnan/client/pages";
import {
  useBank,
  useBirthdays,
  useBudgets,
  useCalendarEvents,
  useFiles,
  useGoals,
  useHealthData,
  useHealthDays,
  useRecentRequests,
  useReminders,
  useUnreadMail,
  useUsage,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { GoalBadge } from "../goals/meta";
import { FileIcon } from "../panels/files/Rows";
import { Empty } from "../panels/ui";
import { TileSkeleton } from "./Waiting";
import { Failed, ROW } from "./parts";

/** Lines of a list on a page: the whole list is on its own screen. */
const LINES = 25;

function Lines({ children }: { children: ReactNode }) {
  return <ul className="m-0 flex list-none flex-col gap-0.5 p-0">{children}</ul>;
}

/** What is not set up yet, and the button that does it. */
export function NotYet({
  children,
  label,
  onClick,
}: {
  children: ReactNode;
  label: string;
  onClick: () => void;
}) {
  return (
    <div className="flex flex-col items-start gap-2">
      <p className="m-0 text-sm text-muted">{children}</p>
      <Button size="compact-sm" variant="light" onClick={onClick}>
        {label}
      </Button>
    </div>
  );
}

/** The last requests. */
export function RequestsTile() {
  const t = useTranslations("composer.recent");
  const ago = useRelativeTime();
  const go = useUi((s) => s.go);
  const recent = useRecentRequests("", true);
  if (recent.isError && !recent.data) return <Failed error={recent.error} />;
  if (!recent.data) return <TileSkeleton kind="requests" />;
  if (recent.data.length === 0) return <Empty>{t("empty")}</Empty>;
  return (
    <Lines>
      {recent.data.map((r) => (
        <li key={r.run_id}>
          <button type="button" className={ROW} onClick={() => go({ panel: null, request: r.run_id })}>
            <span className="min-w-0 flex-1">
              <span className="line-clamp-2" dir="auto">
                {r.question}
              </span>
              <span className="block text-xs text-muted">{ago(r.created_at)}</span>
            </span>
          </button>
        </li>
      ))}
    </Lines>
  );
}

/** The files added or changed last. */
export function FilesTile() {
  const t = useTranslations("pages.files");
  const ago = useRelativeTime();
  const go = useUi((s) => s.go);
  const found = useFiles({ recent: true });
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="files" />;
  if (found.data.files.length === 0) return <Empty>{t("none")}</Empty>;
  return (
    <Lines>
      {found.data.files.slice(0, LINES).map((f) => (
        <li key={f.id}>
          <button type="button" className={ROW} onClick={() => go({ panel: "files", file: f.id })}>
            <span className="shrink-0 text-accent">
              <FileIcon mime={f.mime} />
            </span>
            <span className="min-w-0 flex-1 truncate" dir="auto">
              {f.name}
            </span>
            <span className="shrink-0 text-xs text-muted">{ago(f.updated_at)}</span>
          </button>
        </li>
      ))}
    </Lines>
  );
}

/** The emails nobody read yet, from every inbox. */
export function MailTile() {
  const t = useTranslations("pages.mail");
  const ago = useRelativeTime();
  const openSettings = useUi((s) => s.openSettings);
  const mail = useUnreadMail();
  if (mail.isError && !mail.data) return <Failed error={mail.error} />;
  if (!mail.data) return <TileSkeleton kind="mail" />;
  const { messages, failed, accounts } = mail.data;
  if (accounts === 0)
    return (
      <NotYet label={t("connect")} onClick={() => openSettings("email")}>
        {t("notYet")}
      </NotYet>
    );
  return (
    <div className="flex flex-col gap-2">
      {failed.length > 0 && (
        <NotYet label={t("look")} onClick={() => openSettings("email")}>
          {t("failed", { count: failed.length })}
        </NotYet>
      )}
      {messages.length === 0 && failed.length < accounts && <Empty>{t("none")}</Empty>}
      <Lines>
        {messages.map((m) => (
          <li key={`${m.account_id}/${m.uid}`} className="flex items-start gap-2.5 px-2 py-1.5 text-sm">
            <IconMail size={17} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1">
              <span className="flex items-baseline gap-2">
                <span className="min-w-0 flex-1 truncate font-medium" dir="auto">
                  {m.from.replace(/\s*<[^>]*>$/, "").replace(/^"(.*)"$/, "$1")}
                </span>
                {m.date && <span className="shrink-0 text-xs text-muted">{ago(m.date)}</span>}
              </span>
              <span className="line-clamp-2 text-[13px] text-muted" dir="auto">
                {m.subject || t("noSubject")}
              </span>
            </span>
          </li>
        ))}
      </Lines>
    </div>
  );
}

/** The reminders to come, the closest first. */
export function RemindersTile() {
  const t = useTranslations("inbox.reminders");
  const format = useFormatter();
  const reminders = useReminders(true);
  if (reminders.isError && !reminders.data) return <Failed error={reminders.error} />;
  if (!reminders.data) return <TileSkeleton kind="reminders" />;
  if (reminders.data.length === 0) return <Empty>{t("none")}</Empty>;
  const first = [...reminders.data].sort((a, b) => (a.next_at ?? "9").localeCompare(b.next_at ?? "9"));
  return (
    <Lines>
      {first.slice(0, LINES).map((r) => (
        <li key={r.id} className="flex items-start gap-2.5 px-2 py-1.5 text-sm">
          <IconAlarm size={17} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
          <span className="min-w-0 flex-1">
            <span className="line-clamp-2" dir="auto">
              {r.text}
            </span>
            <span className="block text-xs text-muted">
              {r.next_at &&
                format.dateTime(new Date(r.next_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: r.timezone,
                })}
              {r.repeat !== "never" && ` · ${t(`repeats.${r.repeat}`)}`}
            </span>
          </span>
        </li>
      ))}
    </Lines>
  );
}

/** The birthdays of the people Bragnan knows. */
export function BirthdaysTile() {
  const t = useTranslations("pages.birthdays");
  const tm = useTranslations("memory");
  const format = useFormatter();
  const tz = useTimeZone();
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const list = useBirthdays();
  if (list.isError && !list.data) return <Failed error={list.error} />;
  if (!list.data) return <TileSkeleton kind="birthdays" />;
  if (list.data.length === 0) return <Empty>{t("none")}</Empty>;
  return (
    <Lines>
      {list.data.map((p) => (
        <li key={p.entity_id} className="flex items-start gap-2.5 px-2 py-1.5 text-sm">
          <IconCake size={17} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
          <span className="min-w-0 flex-1">
            <span className="block truncate" dir="auto">
              {p.name}
            </span>
            <span className="block text-xs text-muted">
              {p.next_birthday &&
                format.dateTime(utc(p.next_birthday), { day: "numeric", month: "long", timeZone: "UTC" })}
              {p.age != null && ` · ${tm("people.turns", { age: p.age + 1 })}`}
            </span>
          </span>
          {p.next_birthday && daysTo(p.next_birthday, today) <= 7 && (
            <span className="shrink-0 text-xs font-medium text-accent">
              {t("in", { days: daysTo(p.next_birthday, today) })}
            </span>
          )}
        </li>
      ))}
    </Lines>
  );
}

/** The goals Bragnan keeps at. */
export function GoalsTile() {
  const t = useTranslations("goals");
  const tp = useTranslations("pages.goals");
  const go = useUi((s) => s.go);
  const goals = useGoals();
  if (goals.isError && !goals.data) return <Failed error={goals.error} />;
  if (!goals.data) return <TileSkeleton kind="goals" />;
  const under = goals.data.goals.filter((g) => !isOver(g));
  if (under.length === 0) return <Empty>{tp("none")}</Empty>;
  return (
    <Lines>
      {under.slice(0, LINES).map((g) => {
        const last = lastRun(g);
        return (
          <li key={g.id}>
            <button
              type="button"
              className={ROW}
              onClick={() => go(last ? { panel: null, request: last } : { panel: "tasks", view: "goals" })}
            >
              <span className="min-w-0 flex-1">
                <span className="line-clamp-2" dir="auto">
                  {g.goal}
                </span>
                <span className="block text-xs text-muted">
                  {t("turn", { turn: g.turns, turns: g.max_turns })}
                </span>
              </span>
              <GoalBadge goal={g} />
            </button>
          </li>
        );
      })}
    </Lines>
  );
}

/** A month, with a mark under the days that hold something: a day opens the calendar there. */
export function MonthTile() {
  const t = useTranslations("pages.month");
  const format = useFormatter();
  const locale = useLocale();
  const tz = useTimeZone();
  const go = useUi((s) => s.go);
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const [by, setBy] = useState(0);
  const month = addMonths(today.slice(0, 7), by);
  const weeks = weeksOf(month, weekStartOf(locale));
  const last = weeks.at(-1)!.at(-1)!;
  const events = useCalendarEvents(
    zonedToIso(weeks[0]![0]!, "00:00", tz),
    new Date(Date.parse(zonedToIso(last, "00:00", tz)) + 86_400_000).toISOString(),
  );
  const held = new Set(
    (events.data?.occurrences ?? []).map((e) =>
      e.all_day ? e.start.slice(0, 10) : zonedParts(e.start, tz).date,
    ),
  );
  const step = (label: string, n: number, icon: ReactNode) => (
    <Tooltip label={label}>
      <ActionIcon variant="subtle" color="gray" size={28} aria-label={label} onClick={() => setBy(by + n)}>
        {icon}
      </ActionIcon>
    </Tooltip>
  );
  return (
    <div className="flex h-full flex-col gap-1">
      <div className="flex items-center justify-between">
        {step(t("before"), -1, <IconChevronLeft size={16} aria-hidden="true" />)}
        <UnstyledButton
          className="rounded-lg px-2 text-[13px] font-medium"
          disabled={by === 0}
          data-reason-shown
          title={by === 0 ? undefined : t("now")}
          onClick={() => setBy(0)}
        >
          <span aria-live="polite">
            {format.dateTime(utc(`${month}-01`), { month: "long", year: "numeric", timeZone: "UTC" })}
          </span>
        </UnstyledButton>
        {step(t("after"), 1, <IconChevronRight size={16} aria-hidden="true" />)}
      </div>
      <table className="page-month">
        <thead>
          <tr>
            {weeks[0]!.map((d) => (
              <th key={d} scope="col" abbr={format.dateTime(utc(d), { weekday: "long", timeZone: "UTC" })}>
                {format.dateTime(utc(d), { weekday: "narrow", timeZone: "UTC" })}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weeks.map((week) => (
            <tr key={week[0]}>
              {week.map((day) => (
                <td key={day}>
                  <button
                    type="button"
                    data-out={day.slice(0, 7) !== month || undefined}
                    data-held={held.has(day) || undefined}
                    aria-current={day === today ? "date" : undefined}
                    aria-label={`${format.dateTime(utc(day), { dateStyle: "long", timeZone: "UTC" })}${held.has(day) ? `, ${t("held")}` : ""}`}
                    onClick={() => go({ panel: "calendar", view: "day", date: day })}
                  >
                    {Number(day.slice(8))}
                  </button>
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** What the models cost this month, and how far each limit is. */
export function SpendingTile() {
  const t = useTranslations("pages.spending");
  const format = useFormatter();
  const today = localDay(useNow({ updateInterval: 60_000 }));
  const usage = useUsage(31);
  const budgets = useBudgets();
  const failed = usage.error ?? budgets.error;
  if (failed && !(usage.data && budgets.data)) return <Failed error={failed} />;
  if (!usage.data || !budgets.data) return <TileSkeleton kind="spending" />;
  const { currency } = budgets.data;
  const month = usage.data.filter((d) => d.day.startsWith(today.slice(0, 7)));
  const sum = (days: typeof month) => days.reduce((a, d) => a + d.cost_micros, 0);
  const limits = budgets.data.budgets.filter((b) => b.applies_to_you && b.limit_micros);
  return (
    <div className="flex flex-col gap-3">
      <div>
        <p className="m-0 text-[28px] font-semibold leading-tight tabular-nums">
          {formatMoney(format, sum(month), currency)}
        </p>
        <p className="m-0 text-xs text-muted">
          {t("month", { today: formatMoney(format, sum(month.filter((d) => d.day === today)), currency) })}
        </p>
      </div>
      {limits.slice(0, 4).map((b) => {
        const share = (b.spent_micros / b.limit_micros!) * 100;
        const said = t("of", {
          spent: formatMoney(format, b.spent_micros, currency),
          limit: formatMoney(format, b.limit_micros!, currency),
        });
        return (
          <div key={b.id} className="flex flex-col gap-1 text-xs">
            <span className="flex justify-between gap-2">
              <span>{t(`periods.${b.period === "day" || b.period === "week" ? b.period : "month"}`)}</span>
              <span className="tabular-nums text-muted">{said}</span>
            </span>
            <Progress
              size="sm"
              value={Math.min(share, 100)}
              color={share >= 100 ? "red" : share >= b.alert_percent ? "yellow" : "accent"}
              aria-label={said}
            />
          </div>
        );
      })}
    </div>
  );
}

const HEALTH_ICONS = { steps: IconShoe, sleep: IconMoon, heart: IconHeartbeat, weight: IconScale };

/** A figure and its unit, in any language: the digits are what one reads from afar, the words are smaller. */
function Figure({ children }: { children: string }) {
  return children.split(/(\p{Nd}(?:[\p{Nd}.,٫٬\u00a0\u202f]*\p{Nd})?)/u).map((part, i) =>
    i % 2 ? (
      part
    ) : (
      <span key={i} className="text-xs font-normal text-muted">
        {part}
      </span>
    ),
  );
}

/** The last figure of each measure the phone sent. */
export function HealthTile() {
  const t = useTranslations("pages.health");
  const tm = useTranslations("healthData.measures");
  const td = useTranslations("healthData.days");
  const format = useFormatter();
  const openSettings = useUi((s) => s.openSettings);
  const now = useNow({ updateInterval: 60_000 });
  const today = localDay(now);
  const from = localDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 13));
  const about = useHealthData();
  const found = useHealthDays(from, today);
  if (about.data && about.data.phones.length === 0)
    return (
      <NotYet label={t("connect")} onClick={() => openSettings("healthData")}>
        {t("notYet")}
      </NotYet>
    );
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="health" />;
  const said = (measure: Measure, v: number) => {
    if (measure === "sleep") {
      const m = Math.round(v);
      return td("hours", { hours: Math.floor(m / 60), minutes: String(m % 60).padStart(2, "0") });
    }
    if (measure === "heart") return td("beats", { count: Math.round(v) });
    if (measure === "weight")
      return format.number(v, { style: "unit", unit: "kilogram", maximumFractionDigits: 1 });
    return format.number(v, { maximumFractionDigits: 0 });
  };
  const days = [...found.data].sort((a, b) => b.day.localeCompare(a.day));
  const last = MEASURES.flatMap((measure) => {
    const day = days.find((d) => figure(d, measure) !== null);
    return day ? [{ measure, day: day.day, value: figure(day, measure)! }] : [];
  });
  if (last.length === 0) return <Empty>{td("none")}</Empty>;
  return (
    <dl className="m-0 grid grid-cols-2 gap-2">
      {last.map(({ measure, day, value }) => {
        const Glyph = HEALTH_ICONS[measure];
        return (
          <div key={measure} className="rounded-xl border border-line px-3 py-2">
            <dt className="flex items-center gap-1.5 text-xs text-muted">
              <Glyph size={14} className="shrink-0 text-accent" aria-hidden="true" />
              {tm(measure)}
            </dt>
            <dd className="m-0 text-lg font-semibold tabular-nums">
              <Figure>{said(measure, value)}</Figure>
            </dd>
            <dd className="m-0 text-[11px] text-muted">
              {day === today
                ? t("today")
                : format.dateTime(utc(day), {
                    weekday: "short",
                    day: "numeric",
                    month: "short",
                    timeZone: "UTC",
                  })}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

/** What is on each account, as the bank last said it. */
export function BankTile() {
  const t = useTranslations("pages.bank");
  const format = useFormatter();
  const openSettings = useUi((s) => s.openSettings);
  const bank = useBank();
  if (bank.isError && !bank.data) return <Failed error={bank.error} />;
  if (!bank.data) return <TileSkeleton kind="bank" />;
  if (bank.data.accounts.length === 0)
    return (
      <NotYet label={t("connect")} onClick={() => openSettings("bank")}>
        {t("notYet")}
      </NotYet>
    );
  return (
    <Lines>
      {bank.data.accounts.map((a) => (
        <li key={a.id} className="flex items-center gap-3 px-2 py-1.5 text-sm">
          <span className="min-w-0 flex-1">
            <span className="block truncate" dir="auto">
              {a.name}
            </span>
            <span className="block truncate text-xs text-muted">
              {[
                a.bank,
                a.balance_on &&
                  format.dateTime(utc(a.balance_on.slice(0, 10)), { dateStyle: "medium", timeZone: "UTC" }),
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </span>
          <span className="shrink-0 font-semibold tabular-nums">
            {a.balance == null
              ? t("unknown")
              : format.number(Number(a.balance), { style: "currency", currency: a.currency })}
          </span>
        </li>
      ))}
    </Lines>
  );
}
