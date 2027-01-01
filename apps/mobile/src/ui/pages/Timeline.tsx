/** What happens, day after day (ADR-0288): the same steps, in the same order, as on the web. */
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { addDays, utc } from "@bragnan/client/calendar";
import { localDay } from "@bragnan/client/health";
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
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Icon } from "../icons";
import { Note, Notice } from "../kit";
import { TileSkeleton } from "./Waiting";
import { useWords, type Field, type Labels, type Row } from "../tables/cells";
import { partsOf } from "../tables/values";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { useFill, usePageData } from "./data";
import { Failed } from "./parts";
import { useTick } from "./small";

const parts = (instant: string) => {
  const { day, time } = partsOf(instant);
  return { date: day, time };
};

interface Shown {
  config: TileConfig;
  tone: string;
  /** Of the calendar of the person. */
  events?: readonly Step[];
}

export function TimelineTile({ config, tone }: Shown) {
  return config.calendar ? <WithEvents config={config} tone={tone} /> : <Read config={config} tone={tone} />;
}

function Read({ config, tone, events }: Shown) {
  return config.table_id ? (
    <WithRows id={config.table_id} config={config} tone={tone} events={events} />
  ) : (
    <Timeline config={config} tone={tone} rows={events} />
  );
}

function WithEvents({ config, tone }: Shown) {
  const api = useApi();
  const { instance } = useApp();
  const today = localDay(new Date(useTick(60_000)));
  // Midnight where the phone is.
  const at = (days: number) => new Date(`${addDays(today, days)}T00:00:00`).toISOString();
  const range = { from: at(config.coming ? 0 : -DAYS_BEHIND), to: at(DAYS_AHEAD + 1) };
  const events = useQuery({
    queryKey: ["calendar", instance?.id, "events", range],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/calendar/events", { params: { query: range } })),
  });
  if (events.isError && !events.data) return <Failed error={events.error} />;
  if (!events.data) return <TileSkeleton kind="timeline" />;
  return <Read config={config} tone={tone} events={eventSteps(events.data.occurrences, today, parts)} />;
}

function WithRows({ id, config, tone, events = [] }: Shown & { id: string }) {
  const t = useTranslations("shared.pages.timeline");
  const td = useTranslations("shared.pages.data");
  const tt = useTranslations("shared.tables");
  const words = useWords();
  const api = useApi();
  const { instance } = useApp();
  const { values } = usePageData();
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id } } })),
  });
  const read = table.data ? stepColumns<Field>(config, table.data.fields) : null;
  const also = followed(config.where, values);
  // The filter of the view, as the web app keeps it.
  const view = (table.data?.views.find((v) => v.id === config.view_id)?.config ?? {}) as {
    filter?: { conditions?: never[]; any?: boolean };
  };
  const asked = rowsAsked(read?.day.key ?? "", also ?? []);
  const find = (part: typeof asked.ahead, on: boolean) => {
    const body = {
      conditions: view.filter?.conditions ?? [],
      any: view.filter?.any ?? false,
      ...part,
      also: part.also as never[],
      offset: 0,
    };
    return {
      queryKey: ["tables", instance?.id, id, "rows", body],
      enabled: !!read && !!also && on,
      refetchInterval: LIVE_REREAD_MS,
      queryFn: () => unwrap(api.POST("/api/v1/tables/{id}/rows/find", { params: { path: { id } }, body })),
    };
  };
  const ahead = useQuery(find(asked.ahead, true));
  const behind = useQuery(find(asked.behind, !config.coming));
  if (table.isError) return <Failed error={table.error} />;
  if (!table.data) return <TileSkeleton kind="timeline" />;
  if (!read) return <Notice>{t("noDay")}</Notice>;
  if (!also) return <Note>{td("tableWaits")}</Note>;
  const failed = ahead.error ?? behind.error;
  if (failed && !ahead.data) return <Failed error={failed} />;
  if (!ahead.data || (!behind.data && !config.coming)) return <TileSkeleton kind="timeline" />;
  const steps = [ahead.data, behind.data].flatMap((found) =>
    ((found?.rows ?? []) as Row[]).flatMap((r): Step[] => {
      const at = momentOf(r.cells[read.day.key], parts);
      const says = (f: Field | undefined) => (f ? words(f, r.cells[f.key], found?.labels as Labels) : "");
      const note = says(read.note);
      return at ? [{ ...at, row: r.id, text: says(read.what) || tt("untitled"), ...(note && { note }) }] : [];
    }),
  );
  return <Timeline config={config} rows={[...steps, ...events]} table={id} tone={tone} />;
}

function Timeline({
  config,
  rows = [],
  table,
  tone,
}: {
  config: TileConfig;
  rows?: readonly Step[];
  table?: string;
  tone: string;
}) {
  const t = useTranslations("shared.pages.timeline");
  const theme = useTheme();
  const fill = useFill();
  const { values } = usePageData();
  const [open, setOpen] = useState(false);
  const today = localDay(new Date(useTick(60_000)));
  const { behind, ahead } = daysOf(
    [...ownSteps(config.steps, fill.plain, parts), ...sharedSteps(config.values, values), ...rows],
    today,
  );
  const past = config.coming ? [] : behind;
  if (past.length + ahead.length === 0) return <Note>{t(config.coming ? "noneComing" : "none")}</Note>;
  // What is behind is folded as long as something is to come.
  const folds = past.length > 0 && ahead.length > 0;
  const said = t("behind", { count: past.reduce((n, d) => n + d.steps.length, 0) });
  const days = [...(!folds || open ? past : []), ...ahead];
  return (
    <View>
      {folds && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ expanded: open }}
          accessibilityLabel={said}
          onPress={() => setOpen(!open)}
          style={({ pressed }) => [styles.fold, pressed && { opacity: 0.6 }]}
        >
          <Icon name={open ? "up" : "down"} color={theme.muted} size={16} />
          <Text style={[styles.small, { color: theme.muted }]}>{said}</Text>
        </Pressable>
      )}
      {days.map((d, i) => (
        <Day key={d.day ?? ""} day={d} today={today} last={i === days.length - 1} table={table} tone={tone} />
      ))}
    </View>
  );
}

function Day({
  day: { day, steps },
  today,
  last,
  table,
  tone,
}: {
  day: StepDay;
  today: string;
  last: boolean;
  table?: string;
  tone: string;
}) {
  const t = useTranslations("shared.pages.timeline");
  const theme = useTheme();
  const format = useFormatter();
  const locale = useLocale();
  const router = useRouter();
  const now = day === today;
  const past = day !== null && day < today;
  const timed = steps.some((s) => s.time);
  const name = day
    ? format.dateTime(utc(day), {
        weekday: "short",
        day: "numeric",
        month: "short",
        ...(day.slice(0, 4) !== today.slice(0, 4) && { year: "numeric" }),
        timeZone: "UTC",
      })
    : t("noDate");
  return (
    <View style={styles.day}>
      <View style={styles.rail}>
        <View
          style={[
            styles.dot,
            { borderColor: past ? theme.line : tone, backgroundColor: now ? tone : theme.surface },
          ]}
        />
        {!last && <View style={[styles.thread, { backgroundColor: theme.line }]} />}
      </View>
      <View style={[styles.grow, !last && styles.apart]}>
        <View style={styles.head}>
          <Text
            style={[
              styles.small,
              day !== null && styles.strong,
              { color: day === null || past ? theme.muted : now ? tone : theme.text },
            ]}
          >
            {name}
          </Text>
          {day !== null && (
            <Text style={[styles.away, { color: theme.muted }]}>{dayAway(locale, day, today)}</Text>
          )}
        </View>
        {steps.map((s, i) => {
          const hour =
            s.time &&
            format.dateTime(new Date(`2000-01-01T${s.time}:00Z`), { timeStyle: "short", timeZone: "UTC" });
          const inside = (
            <>
              {timed && <Text style={[styles.small, styles.hour, { color: theme.muted }]}>{hour ?? ""}</Text>}
              <View style={styles.grow}>
                <Text style={[styles.text, { color: past ? theme.muted : theme.text }]}>{s.text}</Text>
                {s.note ? <Text style={[styles.small, { color: theme.muted }]}>{s.note}</Text> : null}
              </View>
            </>
          );
          return s.row && table ? (
            <Pressable
              key={s.row}
              accessibilityRole="button"
              accessibilityLabel={[hour, s.text, s.note].filter(Boolean).join(", ")}
              onPress={() => router.push({ pathname: "/table/[id]", params: { id: table } })}
              style={({ pressed }) => [styles.step, pressed && { opacity: 0.6 }]}
            >
              {inside}
            </Pressable>
          ) : (
            <View key={i} style={styles.step}>
              {inside}
            </View>
          );
        })}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  fold: { flexDirection: "row", alignItems: "center", gap: 6, minHeight: 40 },
  day: { flexDirection: "row", gap: 12 },
  rail: { width: 12, alignItems: "center" },
  dot: { width: 12, height: 12, borderRadius: 6, borderWidth: 2, marginTop: 4 },
  thread: { flex: 1, width: 2, marginTop: 3, marginBottom: -1 },
  grow: { flex: 1 },
  apart: { paddingBottom: 16 },
  head: { flexDirection: "row", flexWrap: "wrap", alignItems: "baseline", gap: 8 },
  step: { flexDirection: "row", alignItems: "baseline", gap: 10, paddingTop: 5 },
  hour: { minWidth: 62, fontVariant: ["tabular-nums"] },
  text: { fontSize: 15, lineHeight: 21 },
  small: { fontSize: 13, lineHeight: 19 },
  away: { fontSize: 12, lineHeight: 17 },
  strong: { fontWeight: "600" },
});
