/** What the person has, in the widgets of a page (ADR-0260): the same as on the web, a few lines of each. */
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { addMonths, utc, weekStartOf, weeksOf } from "@bragnan/client/calendar";
import { figure, localDay, MEASURES, type Measure } from "@bragnan/client/health";
import { formatMoney } from "@bragnan/client/money";
import { daysTo } from "@bragnan/client/pages";
import { unwrap } from "@bragnan/sdk";
import { useRecentRequests } from "@/board";
import { useApi, useApp } from "@/state";
import { FileMark } from "../FileMark";
import type { IconName } from "../icons";
import { Button, IconButton, Note } from "../kit";
import { TileSkeleton } from "./Waiting";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { Failed, Line, LINES, styles } from "./parts";

const MINUTE_MS = 60_000;
/** The server keeps what it read for as long. */
const MAIL_READ_MS = 5 * MINUTE_MS;

const useAgo = () => {
  const format = useFormatter();
  return (at: string) => format.relativeTime(new Date(at), Date.now());
};

/** The last requests. */
export function RequestsTile() {
  const t = useTranslations("shared.composer.recent");
  const router = useRouter();
  const ago = useAgo();
  const recent = useRecentRequests("", true);
  if (recent.isError && !recent.data) return <Failed error={recent.error} />;
  if (!recent.data) return <TileSkeleton kind="requests" />;
  if (recent.data.length === 0) return <Note>{t("empty")}</Note>;
  return (
    <View>
      {recent.data.slice(0, LINES).map((r) => (
        <Line
          key={r.run_id}
          name={r.question}
          about={ago(r.created_at)}
          onPress={() => router.push({ pathname: "/answer/[id]", params: { id: r.run_id } })}
        />
      ))}
    </View>
  );
}

/** The files added or changed last. */
export function FilesTile() {
  const t = useTranslations("shared.pages.files");
  const theme = useTheme();
  const router = useRouter();
  const ago = useAgo();
  const api = useApi();
  const { instance } = useApp();
  const found = useQuery({
    queryKey: ["files", instance?.id, "recent"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { recent: true } } })),
  });
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="files" />;
  if (found.data.files.length === 0) return <Note>{t("none")}</Note>;
  return (
    <View>
      {found.data.files.slice(0, LINES).map((f) => (
        <Pressable
          key={f.id}
          accessibilityRole="button"
          accessibilityLabel={`${f.name}, ${ago(f.updated_at)}`}
          onPress={() => router.push({ pathname: "/file/[id]", params: { id: f.id } })}
          style={({ pressed }) => [styles.line, pressed && { opacity: 0.6 }]}
        >
          <FileMark mime={f.mime} />
          <View style={styles.said}>
            <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
              {f.name}
            </Text>
            <Text style={[styles.about, { color: theme.muted }]}>{ago(f.updated_at)}</Text>
          </View>
        </Pressable>
      ))}
    </View>
  );
}

/** The emails nobody read yet, from every inbox. */
export function MailTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.mail");
  const theme = useTheme();
  const ago = useAgo();
  const api = useApi();
  const { instance } = useApp();
  const mail = useQuery({
    queryKey: ["mail", instance?.id, "unread"],
    staleTime: MAIL_READ_MS,
    queryFn: () => unwrap(api.GET("/api/v1/mail/unread")),
  });
  if (mail.isError && !mail.data) return <Failed error={mail.error} />;
  if (!mail.data) return <TileSkeleton kind="mail" />;
  const { messages, failed, accounts } = mail.data;
  if (accounts === 0) return <Note>{t("notYet")}</Note>;
  return (
    <View>
      {failed.length > 0 && <Note>{t("failed", { count: failed.length })}</Note>}
      {messages.length === 0 && failed.length < accounts && <Note>{t("none")}</Note>}
      {messages.slice(0, LINES).map((m) => (
        <Line
          key={`${m.account_id}/${m.uid}`}
          icon="mail"
          tone={tone}
          name={m.from.replace(/\s*<[^>]*>$/, "").replace(/^"(.*)"$/, "$1")}
          about={m.subject || t("noSubject")}
          end={m.date && <Text style={[styles.about, { color: theme.muted }]}>{ago(m.date)}</Text>}
        />
      ))}
    </View>
  );
}

/** The reminders to come, the closest first. */
export function RemindersTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.inbox.reminders");
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const reminders = useQuery({
    queryKey: ["inbox", "reminders", instance?.id],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/reminders")),
  });
  if (reminders.isError && !reminders.data) return <Failed error={reminders.error} />;
  if (!reminders.data) return <TileSkeleton kind="reminders" />;
  if (reminders.data.length === 0) return <Note>{t("none")}</Note>;
  const first = [...reminders.data].sort((a, b) => (a.next_at ?? "9").localeCompare(b.next_at ?? "9"));
  return (
    <View>
      {first.slice(0, LINES).map((r) => (
        <Line
          key={r.id}
          icon="alarm"
          tone={tone}
          name={r.text}
          about={[
            r.next_at &&
              format.dateTime(new Date(r.next_at), {
                dateStyle: "medium",
                timeStyle: "short",
                timeZone: r.timezone,
              }),
            r.repeat !== "never" && t(`repeats.${r.repeat}`),
          ]
            .filter(Boolean)
            .join(" · ")}
        />
      ))}
    </View>
  );
}

/** The birthdays of the people Bragnan knows. */
export function BirthdaysTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.birthdays");
  const tp = useTranslations("shared.pages");
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const list = useQuery({
    queryKey: ["memory", instance?.id, "birthdays"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/people/birthdays", { params: { query: { days: 60 } } })),
  });
  if (list.isError && !list.data) return <Failed error={list.error} />;
  if (!list.data) return <TileSkeleton kind="birthdays" />;
  if (list.data.length === 0) return <Note>{t("none")}</Note>;
  const today = localDay(new Date());
  return (
    <View>
      {list.data.slice(0, LINES).map((p) => {
        const left = p.next_birthday ? daysTo(p.next_birthday, today) : null;
        return (
          <Line
            key={p.entity_id}
            icon="cake"
            tone={tone}
            name={p.name}
            about={[
              p.next_birthday &&
                format.dateTime(utc(p.next_birthday), { day: "numeric", month: "long", timeZone: "UTC" }),
              p.age != null && tp("turns", { age: p.age + 1 }),
            ]
              .filter(Boolean)
              .join(" · ")}
            end={
              left !== null &&
              left <= 7 && <Text style={[styles.about, { color: tone }]}>{t("in", { days: left })}</Text>
            }
          />
        );
      })}
    </View>
  );
}

/** The goals Bragnan keeps at. */
export function GoalsTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages");
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const goals = useQuery({
    queryKey: ["goals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/goals")),
  });
  if (goals.isError && !goals.data) return <Failed error={goals.error} />;
  if (!goals.data) return <TileSkeleton kind="goals" />;
  const under = goals.data.goals.filter((g) => g.state !== "reached" && g.state !== "stopped");
  if (under.length === 0) return <Note>{t("goals.none")}</Note>;
  return (
    <View>
      {under.slice(0, LINES).map((g) => {
        const last = g.done.findLast((d) => d.run_id)?.run_id;
        // A turn under way may wait for an answer of the person.
        const state = g.state === "working" && g.run_status === "waiting_user" ? "asking" : g.state;
        return (
          <Line
            key={g.id}
            icon="goal"
            tone={tone}
            name={g.goal}
            about={[t(`goal.states.${state}`), t("goal.turn", { turn: g.turns, turns: g.max_turns })].join(
              " · ",
            )}
            onPress={last ? () => router.push({ pathname: "/answer/[id]", params: { id: last } }) : undefined}
          />
        );
      })}
    </View>
  );
}

/** A month, with a mark under the days that hold something. */
export function MonthTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.month");
  const theme = useTheme();
  const format = useFormatter();
  const locale = useLocale();
  const api = useApi();
  const { instance } = useApp();
  const today = localDay(new Date());
  const [by, setBy] = useState(0);
  const month = addMonths(today.slice(0, 7), by);
  const weeks = weeksOf(month, weekStartOf(locale));
  // Midnight where the phone is, the day after the last one included.
  const range = {
    from: new Date(`${weeks[0]![0]}T00:00:00`).toISOString(),
    to: new Date(Date.parse(`${weeks.at(-1)!.at(-1)}T00:00:00`) + 86_400_000).toISOString(),
  };
  const events = useQuery({
    queryKey: ["calendar", instance?.id, "events", range],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/calendar/events", { params: { query: range } })),
  });
  const held = new Set(
    (events.data?.occurrences ?? []).map((e) =>
      e.all_day ? e.start.slice(0, 10) : localDay(new Date(e.start)),
    ),
  );
  return (
    <View>
      <View style={own.months}>
        <IconButton icon="previous" label={t("before")} onPress={() => setBy(by - 1)} />
        <Pressable
          accessibilityRole="button"
          accessibilityHint={by === 0 ? undefined : t("now")}
          disabled={by === 0}
          onPress={() => setBy(0)}
        >
          <Text accessibilityLiveRegion="polite" style={[styles.name, styles.strong, { color: theme.text }]}>
            {format.dateTime(utc(`${month}-01`), { month: "long", year: "numeric", timeZone: "UTC" })}
          </Text>
        </Pressable>
        <IconButton icon="next" label={t("after")} onPress={() => setBy(by + 1)} />
      </View>
      <View style={own.week}>
        {weeks[0]!.map((day) => (
          <Text key={day} style={[styles.about, own.day, { color: theme.muted }]}>
            {format.dateTime(utc(day), { weekday: "narrow", timeZone: "UTC" })}
          </Text>
        ))}
      </View>
      {weeks.map((week) => (
        <View key={week[0]} style={own.week}>
          {week.map((day) => {
            const now = day === today;
            const said = format.dateTime(utc(day), { dateStyle: "long", timeZone: "UTC" });
            return (
              <View
                key={day}
                accessible
                accessibilityLabel={held.has(day) ? `${said}, ${t("held")}` : said}
                style={[own.cell, day.slice(0, 7) !== month && own.pale]}
              >
                <View style={[own.round, now && { backgroundColor: tone }]}>
                  <Text style={[styles.name, { color: now ? theme.accentText : theme.text }]}>
                    {Number(day.slice(8))}
                  </Text>
                </View>
                <View style={[own.dot, held.has(day) && { backgroundColor: tone }]} />
              </View>
            );
          })}
        </View>
      ))}
    </View>
  );
}

/** What the models cost this month, and how far each limit is. */
export function SpendingTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.spending");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const usage = useQuery({
    queryKey: ["billing", instance?.id, "usage"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/usage", { params: { query: { days: 31 } } })),
  });
  const budgets = useQuery({
    queryKey: ["billing", instance?.id, "budgets"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/budgets")),
  });
  const failed = usage.error ?? budgets.error;
  if (failed && !(usage.data && budgets.data)) return <Failed error={failed} />;
  if (!usage.data || !budgets.data) return <TileSkeleton kind="spending" />;
  const { currency } = budgets.data;
  const today = localDay(new Date());
  const month = usage.data.filter((d) => d.day.startsWith(today.slice(0, 7)));
  const sum = (days: typeof month) => days.reduce((a, d) => a + d.cost_micros, 0);
  const limits = budgets.data.budgets.filter((b) => b.applies_to_you && b.limit_micros);
  return (
    <View style={own.spending}>
      <View>
        <Text style={[own.sum, { color: theme.text }]}>{formatMoney(format, sum(month), currency)}</Text>
        <Note>
          {t("month", { today: formatMoney(format, sum(month.filter((d) => d.day === today)), currency) })}
        </Note>
      </View>
      {limits.slice(0, 4).map((b) => {
        const share = (b.spent_micros / b.limit_micros!) * 100;
        return (
          <View key={b.id} style={own.limit}>
            <View style={own.both}>
              <Text style={[styles.about, { color: theme.text }]}>
                {t(`periods.${b.period === "day" || b.period === "week" ? b.period : "month"}`)}
              </Text>
              <Text style={[styles.about, { color: theme.muted }]}>
                {t("of", {
                  spent: formatMoney(format, b.spent_micros, currency),
                  limit: formatMoney(format, b.limit_micros!, currency),
                })}
              </Text>
            </View>
            <View style={[own.bar, { backgroundColor: theme.line }]}>
              <View
                style={[
                  own.bar,
                  {
                    width: `${Math.min(share, 100)}%`,
                    backgroundColor:
                      share >= 100 ? theme.danger : share >= b.alert_percent ? theme.warn : tone,
                  },
                ]}
              />
            </View>
          </View>
        );
      })}
    </View>
  );
}

const HEALTH_ICONS: Record<Measure, IconName> = {
  steps: "shoe",
  sleep: "moon",
  heart: "heartbeat",
  weight: "compare",
};

/** The last figure of each measure a phone sent. */
export function HealthTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.health");
  const ts = useTranslations("shared.health");
  const format = useFormatter();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const about = useQuery({
    queryKey: ["health", instance?.id, "overview"],
    queryFn: () => unwrap(api.GET("/api/v1/health-data")),
  });
  const found = useQuery({
    queryKey: ["health", instance?.id, "days"],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/health-data/days")),
  });
  if (about.data?.phones.length === 0)
    return (
      <View style={styles.rows}>
        <Note>{t("notYet")}</Note>
        <Button small kind="light" label={t("connect")} onPress={() => router.push("/health")} />
      </View>
    );
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="health" />;
  const said = (measure: Measure, v: number) => {
    if (measure === "sleep") {
      const m = Math.round(v);
      return ts("hours", { hours: Math.floor(m / 60), minutes: String(m % 60).padStart(2, "0") });
    }
    if (measure === "heart") return ts("beats", { count: Math.round(v) });
    if (measure === "weight")
      return format.number(v, { style: "unit", unit: "kilogram", maximumFractionDigits: 1 });
    return format.number(v, { maximumFractionDigits: 0 });
  };
  const today = localDay(new Date());
  const days = [...found.data].sort((a, b) => b.day.localeCompare(a.day));
  const last = MEASURES.flatMap((measure) => {
    const day = days.find((d) => figure(d, measure) !== null);
    return day ? [{ measure, day: day.day, value: figure(day, measure)! }] : [];
  });
  if (last.length === 0) return <Note>{t("notYet")}</Note>;
  return (
    <View>
      {last.map(({ measure, day, value }) => (
        <Line
          key={measure}
          icon={HEALTH_ICONS[measure]}
          tone={tone}
          name={said(measure, value)}
          about={[
            ts(`measures.${measure}`),
            day === today
              ? t("today")
              : format.dateTime(utc(day), {
                  weekday: "short",
                  day: "numeric",
                  month: "short",
                  timeZone: "UTC",
                }),
          ].join(" · ")}
          onPress={() => router.push("/health")}
        />
      ))}
    </View>
  );
}

/** What is on each account, as the bank last said it. */
export function BankTile() {
  const t = useTranslations("shared.pages.bank");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const bank = useQuery({
    queryKey: ["bank", instance?.id],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/bank")),
  });
  if (bank.isError && !bank.data) return <Failed error={bank.error} />;
  if (!bank.data) return <TileSkeleton kind="bank" />;
  if (bank.data.accounts.length === 0) return <Note>{t("notYet")}</Note>;
  return (
    <View>
      {bank.data.accounts.map((a) => (
        <Line
          key={a.id}
          name={a.name}
          about={[
            a.bank,
            a.balance_on &&
              format.dateTime(utc(a.balance_on.slice(0, 10)), { dateStyle: "medium", timeZone: "UTC" }),
          ]
            .filter(Boolean)
            .join(" · ")}
          end={
            <Text style={[styles.name, styles.strong, { color: theme.text }]}>
              {a.balance == null
                ? t("unknown")
                : format.number(Number(a.balance), { style: "currency", currency: a.currency })}
            </Text>
          }
        />
      ))}
    </View>
  );
}

const own = StyleSheet.create({
  months: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
  week: { flexDirection: "row" },
  day: { flex: 1, textAlign: "center" },
  cell: { flex: 1, alignItems: "center", paddingVertical: 2 },
  round: { width: 32, height: 32, borderRadius: 16, alignItems: "center", justifyContent: "center" },
  dot: { width: 5, height: 5, borderRadius: 3, marginTop: 1 },
  pale: { opacity: 0.4 },
  spending: { gap: 12 },
  sum: { fontSize: 28, lineHeight: 34, fontWeight: "600", fontVariant: ["tabular-nums"] },
  limit: { gap: 5 },
  both: { flexDirection: "row", justifyContent: "space-between", gap: 8 },
  bar: { height: 6, borderRadius: 3, overflow: "hidden" },
});
