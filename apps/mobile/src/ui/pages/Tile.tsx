/** What a widget of a page shows (ADR-0260), read as on its own screen. */
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { useEffect, useState } from "react";
import { View } from "react-native";
import { useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { configOf, isTileKind, isWhen, WEEK_DAYS, whenOf, type When } from "@bragnan/client/pages";
import { chosenField, type ChartLooks } from "@bragnan/client/tableChart";
import { laneFields } from "@bragnan/client/tableLanes";
import { cityOf, deviceZone } from "@bragnan/client/timeZone";
import { followed, type FollowedColumn } from "@bragnan/client/values";
import { unwrap } from "@bragnan/sdk";
import { useInboxCount } from "@/board";
import type { Page, PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { subjectName } from "@/subjects";
import { InCard } from "../answer/parts";
import { Scene } from "../answer/Scene";
import { AnswerValues } from "../answer/context";
import { Button, Note } from "../kit";
import { Markdown } from "../Markdown";
import { TileSkeleton } from "./Waiting";
import { TaskRow } from "../TaskRow";
import { Cards } from "../tables/Cards";
import { titleField, useWords, type Labels, type Row } from "../tables/cells";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { useFill, usePageData } from "./data";
import { DayOf, Followed, PlaceOf } from "./follow";
import { FileTile, FolderTile, useOpenFolder } from "./files";
import { Failed, Line, LINES, styles } from "./parts";
import { BriefTile } from "./BriefTile";
import { ChartTile } from "./Chart";
import { HtmlTile, SiteTile } from "./Embeds";
import { DevicesTile } from "./DevicesTile";
import { HabitsTile } from "./HabitsTile";
import { MemoriesTile } from "./MemoriesTile";
import { NewsTile } from "./NewsTile";
import { SpaceTile } from "./SpaceTile";
import { TurnsTile } from "./TurnsTile";
import { MediaTile } from "./MediaTile";
import { FormTile } from "./FormTile";
import { AlbumTile, ButtonsTile, ChecklistTile, MapTile, PollTile } from "./more";
import { CurrenciesTile } from "./Currencies";
import { CountdownTile, ImageTile, LinksTile, TimerTile, WeatherTile } from "./small";
import { QrTile } from "./QrTile";
import { ServerTile, TerminalTile } from "./server";
import { Symbolled } from "./Symbolled";
import {
  BankTile,
  BirthdaysTile,
  FilesTile,
  GoalsTile,
  HealthTile,
  MailTile,
  MonthTile,
  RemindersTile,
  RequestsTile,
  SpendingTile,
} from "./things";
import { TimelineTile } from "./Timeline";
import { ValuesTile } from "./ValuesTile";
import { WrittenTile } from "./WrittenTile";

/** Columns beside the name of a row. */
const BESIDE = 2;
/** What the server gives of a table at once at most: cards are not in pages. */
const MOST_CARDS = 500;
/** Days ahead in the agenda. */
const DAYS = WEEK_DAYS;
const DAY_MS = 86_400_000;
/** Of a timer nobody set. */
const USUAL_MINUTES = 25;

/** The screen of the phone a widget is a part of; nothing when it has none. */
export function useWayTo(tile: PageTile): (() => void) | null {
  const router = useRouter();
  const openFolder = useOpenFolder();
  const config = configOf(tile.config);
  switch (tile.kind) {
    case "answer":
      return config.run_id
        ? () => router.push({ pathname: "/answer/[id]", params: { id: config.run_id! } })
        : null;
    case "table":
    case "chart":
    case "timeline":
      return config.table_id
        ? () => router.push({ pathname: "/table/[id]", params: { id: config.table_id! } })
        : null;
    case "tasks":
      return () => router.navigate("/tasks");
    case "inbox":
    case "reminders":
      return () => router.navigate("/inbox");
    case "files":
      return () => router.navigate("/files");
    case "folder":
      return () => openFolder(config.folder_id ?? "");
    case "health":
      return () => router.push("/health");
    case "space":
      return config.thread_id
        ? () => router.push({ pathname: "/thread/[id]", params: { id: config.thread_id! } })
        : () => router.push({ pathname: "/spaces", params: { space: config.space_id } });
    case "image":
    case "media":
    case "scene":
      return config.file_id
        ? () => router.push({ pathname: "/file/[id]", params: { id: config.file_id! } })
        : null;
    default:
      return null;
  }
}

export function TileBody({ page, tile, tone }: { page: Page; tile: PageTile; tone: string }) {
  const t = useTranslations("shared.pages");
  const router = useRouter();
  const config = configOf(tile.config);
  const fill = useFill();
  if (!isTileKind(tile.kind)) return <Note>{t("kinds.unknown.about")}</Note>;
  switch (tile.kind) {
    case "answer":
      return (
        // Read as it is under its request: what lives in it is read through that request (ADR-0138).
        <Followed names={config.follows}>
          {(given, change) => (
            <AnswerValues
              id={config.run_id ?? ""}
              ask={() => undefined}
              asking={false}
              written
              over
              given={given}
              onGiven={change}
            >
              <Markdown source={config.text ?? ""} />
            </AnswerValues>
          )}
        </Followed>
      );
    case "note":
      return config.text ? (
        <Markdown source={fill.markdown(config.text)} />
      ) : (
        <Note>{t("tile.emptyNote")}</Note>
      );
    case "table":
      return config.table_id ? (
        <InCard value>
          <TableTile id={config.table_id} view={config.view_id} where={config.where} />
        </InCard>
      ) : null;
    case "chart":
      return config.table_id ? (
        <InCard value>
          <ChartTile id={config.table_id} config={config} />
        </InCard>
      ) : null;
    case "site":
      return <SiteTile page={page} tile={tile} tone={tone} />;
    case "html":
      return <HtmlTile page={page} tile={tile} />;
    case "form":
      return config.table_id ? <FormTile id={config.table_id} config={config} /> : null;
    case "qr":
      return <QrTile text={fill.plain(config.text ?? "")} />;
    case "values":
      return <ValuesTile names={config.values ?? []} gauges={config.gauges} />;
    case "map":
      return (
        <InCard value>
          <MapTile config={config} />
        </InCard>
      );
    case "timeline":
      return <TimelineTile config={config} tone={tone} />;
    case "checklist":
      return <ChecklistTile page={page} tile={tile} config={config} tone={tone} />;
    case "poll":
      return <PollTile page={page} tile={tile} config={config} tone={tone} />;
    case "habits":
      return <HabitsTile page={page} tile={tile} config={config} tone={tone} />;
    case "turns":
      return <TurnsTile page={page} tile={tile} config={config} tone={tone} />;
    case "memories":
      return <MemoriesTile />;
    case "buttons":
      return <ButtonsTile buttons={config.buttons ?? []} />;
    case "album":
      return config.folder_id ? <AlbumTile folder={config.folder_id} /> : null;
    case "app":
      return <Note>{t("phone.app")}</Note>;
    case "agenda":
      return <AgendaTile tone={tone} when={whenOf(config)} />;
    case "tasks":
      return <TasksTile when={whenOf(config)} />;
    case "inbox":
      return <InboxTile tone={tone} />;
    case "automations":
      return <AutomationsTile />;
    case "brief":
      return <BriefTile />;
    case "written":
      return config.automation_id ? <WrittenTile id={config.automation_id} /> : null;
    case "space":
      return <SpaceTile config={config} />;
    case "devices":
      return <DevicesTile config={config} tone={tone} />;
    case "news":
      return <NewsTile page={page} tile={tile} tone={tone} />;
    case "clock":
      return <ClockTile zone={config.zone} symbol={config.symbol} tone={tone} />;
    case "ask":
      return (
        <Button kind="light" icon="ask" label={t("ask.label")} onPress={() => router.navigate("/chat")} />
      );
    case "requests":
      return <RequestsTile />;
    case "files":
      return <FilesTile />;
    case "folder":
      return <FolderTile id={tile.id} config={config} tone={tone} />;
    case "file":
      return <FileTile config={config} tone={tone} />;
    case "mail":
      return <MailTile tone={tone} />;
    case "reminders":
      return <RemindersTile tone={tone} />;
    case "birthdays":
      return <BirthdaysTile tone={tone} />;
    case "goals":
      return <GoalsTile tone={tone} />;
    case "month":
      return <MonthTile tone={tone} />;
    case "weather":
      return <PlaceOf config={config}>{(found) => <WeatherTile config={found} tone={tone} />}</PlaceOf>;
    case "currencies":
      return <CurrenciesTile config={config} />;
    case "links":
      return <LinksTile links={config.links ?? []} tone={tone} />;
    case "countdown":
      return (
        <DayOf config={config}>
          {(day) => <CountdownTile day={day} symbol={config.symbol} tone={tone} />}
        </DayOf>
      );
    case "timer":
      return (
        <TimerTile
          id={tile.id}
          minutes={config.minutes ?? USUAL_MINUTES}
          symbol={config.symbol}
          tone={tone}
        />
      );
    case "image":
      return config.file_id ? (
        <ImageTile id={config.file_id} title={tile.title ? fill.plain(tile.title) : null} />
      ) : null;
    case "media":
      return <MediaTile config={config} title={tile.title ? fill.plain(tile.title) : null} tone={tone} />;
    case "scene":
      return config.file_id ? (
        <InCard value>
          <Scene key={config.file_id} file={config.file_id} />
        </InCard>
      ) : null;
    case "spending":
      return <SpendingTile tone={tone} />;
    case "health":
      return <HealthTile tone={tone} />;
    case "bank":
      return <BankTile />;
    case "server":
      return <ServerTile tone={tone} />;
    case "terminal":
      return <TerminalTile />;
  }
}

/** How a view that is a chart is drawn, as a widget says it. */
const looksOf = ({ chart, group_by, split_by, against, period, measure }: ChartLooks): ChartLooks => ({
  chart,
  group_by,
  split_by,
  against,
  period,
  measure,
});

function TableTile({
  id,
  view,
  where,
}: {
  id: string;
  view?: string;
  /** Only the rows whose column is what a value of the page is worth (ADR-0285). */
  where?: readonly FollowedColumn[];
}) {
  const t = useTranslations("shared.pages.tile");
  const td = useTranslations("shared.pages.data");
  const { values } = usePageData();
  const also = followed(where, values);
  const tt = useTranslations("shared.tables");
  const format = useFormatter();
  const router = useRouter();
  const words = useWords();
  const api = useApi();
  const { instance } = useApp();
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id } } })),
  });
  const shown = table.data?.views.find((v) => v.id === view);
  // The filter and the order of the view, as the web app keeps them.
  const config = (shown?.config ?? {}) as {
    filter?: { conditions?: never[]; any?: boolean };
    sort?: never[];
    hidden?: string[];
    group_by?: string | null;
  };
  // Its choice may have been deleted since: its rows are shown all the same.
  const lane =
    shown?.kind === "columns" && table.data
      ? chosenField(laneFields(table.data.fields), config.group_by)
      : undefined;
  const body = {
    conditions: config.filter?.conditions ?? [],
    any: config.filter?.any ?? false,
    also: (also ?? []) as never[],
    sort: config.sort ?? [],
    limit: lane ? MOST_CARDS : LINES,
    offset: 0,
  };
  const rows = useQuery({
    queryKey: ["tables", instance?.id, id, "rows", body],
    enabled: !!table.data && !!also && shown?.kind !== "chart",
    queryFn: () => unwrap(api.POST("/api/v1/tables/{id}/rows/find", { params: { path: { id } }, body })),
  });
  if (table.isError) return <Failed error={table.error} />;
  // Without what the rows are compared with, all of them would be there.
  if (!also) return <Note>{td("tableWaits")}</Note>;
  if (shown?.kind === "chart")
    return (
      <ChartTile id={id} config={{ ...looksOf(shown.config), view_id: view, where: where && [...where] }} />
    );
  if (rows.isError) return <Failed error={rows.error} />;
  if (!table.data || !rows.data) return <TileSkeleton kind="table" />;
  const title = titleField(table.data.fields);
  const beside = table.data.fields
    .filter((f) => f.id !== title?.id && f.kind !== "long_text" && !config.hidden?.includes(f.key))
    .slice(0, BESIDE + 1);
  const { labels, total } = rows.data as { labels: Labels; total: number };
  const found = rows.data.rows as Row[];
  if (lane)
    return (
      <Cards
        table={table.data}
        lane={lane}
        fields={table.data.fields.filter((f) => !config.hidden?.includes(f.key))}
        rows={found}
        labels={labels}
        total={total}
        onOpen={() => router.push({ pathname: "/table/[id]", params: { id } })}
      />
    );
  if (found.length === 0) return <Note>{tt("noRowYet")}</Note>;
  return (
    <View>
      {found.map((r) => (
        <Line
          key={r.id}
          name={(title && words(title, r.cells[title.key], labels)) || tt("untitled")}
          about={beside
            .map((f) => words(f, r.cells[f.key], labels))
            .filter(Boolean)
            .join(" · ")}
          onPress={() => router.push({ pathname: "/table/[id]", params: { id } })}
        />
      ))}
      {total > found.length && (
        <Note>{t("firstRows", { shown: format.number(found.length), total: format.number(total) })}</Note>
      )}
    </View>
  );
}

/** The day something is on where the phone is, `2027-01-31`. */
function dayHere(at: string | Date): string {
  const d = new Date(at);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

function AgendaTile({ tone, when }: { tone: string; when: When | null }) {
  const t = useTranslations("shared.pages.agenda");
  const tn = useTranslations("shared.pages.whenNone");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  // From midnight where the phone is.
  const [from] = useState(() => new Date(new Date().setHours(0, 0, 0, 0)));
  const range = { from: from.toISOString(), to: new Date(from.getTime() + DAYS * DAY_MS).toISOString() };
  const accounts = useQuery({
    queryKey: ["calendar", instance?.id, "accounts"],
    queryFn: () => unwrap(api.GET("/api/v1/calendar/accounts")),
  });
  const events = useQuery({
    queryKey: ["calendar", instance?.id, "events", range],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/calendar/events", { params: { query: range } })),
  });
  if (accounts.data?.accounts.length === 0) return <Note>{t("none")}</Note>;
  if (events.isError) return <Failed error={events.error} />;
  if (!events.data) return <TileSkeleton kind="agenda" />;
  const now = new Date();
  const left = events.data.occurrences
    .filter((e) => e.all_day || new Date(e.end) > now)
    .filter((e) => !when || isWhen(e.all_day ? e.start.slice(0, 10) : dayHere(e.start), when, dayHere(now)))
    .sort((a, b) => a.start.localeCompare(b.start))
    .slice(0, LINES);
  if (left.length === 0) return <Note>{when ? tn(when, { days: DAYS }) : t("free", { days: DAYS })}</Note>;
  return (
    <View>
      {left.map((e) => {
        // An event of the whole day has no zone: its day is the one that is written.
        const at = e.all_day ? new Date(`${e.start.slice(0, 10)}T12:00:00`) : new Date(e.start);
        const today = at.toDateString() === now.toDateString() || at < from;
        const day = today ? t("today") : format.dateTime(at, { weekday: "short", day: "numeric" });
        const hour = e.all_day ? t("allDay") : format.dateTime(at, { timeStyle: "short" });
        return (
          <View
            key={`${e.event_id}/${e.start}`}
            accessible
            accessibilityLabel={`${day}, ${hour}, ${e.title}`}
            style={styles.line}
          >
            <View style={styles.when}>
              <Text style={[styles.about, { color: theme.muted }]}>{day}</Text>
              <Text style={[styles.about, { color: tone }]}>{hour}</Text>
            </View>
            <Text numberOfLines={2} style={[styles.name, styles.said, { color: theme.text }]}>
              {e.title}
            </Text>
          </View>
        );
      })}
    </View>
  );
}

function TasksTile({ when }: { when: When | null }) {
  const t = useTranslations("shared.tasks");
  const tn = useTranslations("shared.pages.whenNone");
  const api = useApi();
  const qc = useQueryClient();
  const { instance } = useApp();
  const query = { place: "all", review: false, status: "todo,in_progress", sort: "due" };
  const tasks = useQuery({
    queryKey: ["tasks", instance?.id, query],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tasks", { params: { query } })),
  });
  const labels = useQuery({
    queryKey: ["tasks", instance?.id, "labels"],
    queryFn: () => unwrap(api.GET("/api/v1/task-labels")),
  });
  const done = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.PATCH("/api/v1/tasks/{id}", { params: { path: { id } }, body: { status: "done" } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["tasks"] }),
  });
  if (tasks.isError) return <Failed error={tasks.error} />;
  if (!tasks.data) return <TileSkeleton kind="tasks" />;
  const today = dayHere(new Date());
  const those = when
    ? tasks.data.filter((x) => isWhen(x.due_at ? dayHere(x.due_at) : null, when, today))
    : tasks.data;
  if (those.length === 0) return <Note>{when ? tn(when, { days: DAYS }) : t("empty")}</Note>;
  return (
    <View style={styles.rows}>
      {done.isError && <Failed error={done.error} />}
      {those.slice(0, LINES).map((task) => (
        <TaskRow
          key={task.id}
          task={task}
          labels={labels.data ?? []}
          busy={done.isPending && done.variables === task.id}
          onTick={() => done.mutate(task.id)}
        />
      ))}
    </View>
  );
}

function InboxTile({ tone }: { tone: string }) {
  const t = useTranslations("shared.pages.inbox");
  const ti = useTranslations("shared.inbox");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const count = useInboxCount().data;
  const subjects = useQuery({
    queryKey: ["inbox", "subjects", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/subjects")),
  });
  if (subjects.isError) return <Failed error={subjects.error} />;
  if (!subjects.data || !count) return <TileSkeleton kind="inbox" />;
  const waiting = (count.pending_approvals ?? 0) + (count.pending_proposals ?? 0);
  const unread = subjects.data.filter((s) => s.unread > 0).slice(0, LINES);
  if (waiting === 0 && unread.length === 0) return <Note>{t("nothing")}</Note>;
  return (
    <View>
      {waiting > 0 && (
        <Line
          icon="ask"
          tone={tone}
          name={t("waiting", { count: waiting })}
          onPress={() => router.navigate("/inbox")}
        />
      )}
      {unread.map((s) => (
        <Line
          key={s.id}
          name={subjectName(s, ti)}
          end={<Text style={[styles.about, { color: tone }]}>{s.unread > 99 ? "99+" : s.unread}</Text>}
          onPress={() => router.push({ pathname: "/subject/[id]", params: { id: s.id } })}
        />
      ))}
      {waiting === 0 && unread.length === 0 && <Text style={{ color: theme.muted }}>{t("nothing")}</Text>}
    </View>
  );
}

function AutomationsTile() {
  const t = useTranslations("shared.pages.automations");
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const automations = useQuery({
    queryKey: ["automations", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/automations")),
  });
  if (automations.isError) return <Failed error={automations.error} />;
  if (!automations.data) return <TileSkeleton kind="automations" />;
  const active = automations.data
    .filter((a) => a.status === "active")
    .sort((a, b) => (a.next_run_at ?? "9").localeCompare(b.next_run_at ?? "9"))
    .slice(0, LINES);
  if (active.length === 0) return <Note>{t("none")}</Note>;
  return (
    <View>
      {active.map((a) => (
        <Line
          key={a.id}
          name={a.name}
          about={
            a.next_run_at && t("next", { when: format.relativeTime(new Date(a.next_run_at), Date.now()) })
          }
        />
      ))}
    </View>
  );
}

function ClockTile({ zone, symbol, tone }: { zone?: string; symbol?: string; tone: string }) {
  const theme = useTheme();
  const format = useFormatter();
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const each = setInterval(() => setNow(new Date()), 1_000);
    return () => clearInterval(each);
  }, []);
  const timeZone = zone ?? deviceZone() ?? undefined;
  return (
    <View style={styles.clock}>
      <Symbolled kind="clock" symbol={symbol} tone={tone}>
        <Text style={[styles.time, { color: theme.text }]}>
          {format.dateTime(now, { timeStyle: "short", timeZone })}
        </Text>
      </Symbolled>
      <Text style={[styles.about, { color: theme.muted }]}>
        {format.dateTime(now, { weekday: "long", day: "numeric", month: "long", timeZone })}
      </Text>
      {zone && <Text style={[styles.about, { color: tone }]}>{cityOf(zone)}</Text>}
    </View>
  );
}
