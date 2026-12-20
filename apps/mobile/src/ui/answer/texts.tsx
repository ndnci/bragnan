import { useState, type ReactNode } from "react";
import { Linking, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { utc, weeksOf } from "@bragnan/client/calendar";
import { mix } from "@bragnan/client/chart";
import { diffLines } from "@bragnan/client/diff";
import {
  siteOf,
  type AccordionView,
  type BoardView,
  type Branch,
  type CalendarView,
  type CalloutView,
  type CardsView,
  type DiffView,
  type ProsConsView,
  type SourcesView,
  type StepsView,
  type TabsView,
  type TimelineView,
  type TreeView,
} from "@bragnan/client/views";
import { FilePicture } from "../FilePicture";
import { MONO } from "../fonts";
import { useTheme } from "../theme";
import { FactList } from "./figures";
import { Frame, Line, Prose, Small, Tag, toneInk } from "./parts";

const open = (url: string) => void Linking.openURL(url).catch(() => undefined);

/** A way to follow: what is done, where one is, what is left. */
export function Steps({ title, items }: StepsView) {
  const t = useTranslations("views");
  const theme = useTheme();
  return (
    <Frame title={title}>
      <View>
        {items.map((item, i) => {
          const reached = item.status === "done" || item.status === "now";
          return (
            <Stop
              key={i}
              last={i === items.length - 1}
              size={26}
              bullet={
                <View
                  style={[
                    styles.bullet,
                    { borderColor: reached ? theme.accent : theme.line },
                    item.status === "done" && { backgroundColor: theme.accent },
                  ]}
                >
                  <Text
                    accessibilityLabel={item.status === "done" ? t("done") : undefined}
                    style={[styles.number, { color: item.status === "done" ? theme.accentText : theme.text }]}
                  >
                    {item.status === "done" ? "✓" : i + 1}
                  </Text>
                </View>
              }
            >
              <View style={styles.wrap}>
                <Line style={styles.strong}>{item.title}</Line>
                {item.status === "now" && <Tag>{t("now")}</Tag>}
              </View>
              {item.text && <Prose muted>{item.text}</Prose>}
            </Stop>
          );
        })}
      </View>
    </Frame>
  );
}

/** What happens, in order. */
export function TimelineOf({ title, items }: TimelineView) {
  const theme = useTheme();
  return (
    <Frame title={title}>
      <View>
        {items.map((item, i) => (
          <Stop
            key={i}
            last={i === items.length - 1}
            size={14}
            bullet={<View style={[styles.dot, { backgroundColor: theme.accent }]} />}
          >
            {item.when && <Small style={{ color: theme.accent }}>{item.when}</Small>}
            <Line style={styles.strong}>{item.title}</Line>
            {item.text && <Prose muted>{item.text}</Prose>}
          </Stop>
        ))}
      </View>
    </Frame>
  );
}

/** A place on a line that goes down. */
function Stop({
  bullet,
  size,
  last,
  children,
}: {
  bullet: ReactNode;
  size: number;
  last: boolean;
  children: ReactNode;
}) {
  const theme = useTheme();
  return (
    <View style={styles.stop}>
      <View style={[styles.rail, { width: size }]}>
        {bullet}
        {!last && <View style={[styles.way, { backgroundColor: theme.line }]} />}
      </View>
      <View style={[styles.grow, styles.tight, !last && styles.after]}>{children}</View>
    </View>
  );
}

export function TabsOf({ items }: TabsView) {
  const theme = useTheme();
  const [at, setAt] = useState(0);
  return (
    <Frame>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} accessibilityRole="tablist">
        {items.map((item, i) => (
          <Pressable
            key={i}
            accessibilityRole="tab"
            accessibilityState={{ selected: i === at }}
            onPress={() => setAt(i)}
            style={[styles.tab, { borderColor: i === at ? theme.accent : theme.line }]}
          >
            <Text style={[styles.strong, { color: i === at ? theme.accent : theme.muted }]}>
              {item.title}
            </Text>
          </Pressable>
        ))}
      </ScrollView>
      {/* All stay there: a slider in one changes the figures of another. */}
      {items.map((item, i) => (
        <View key={i} style={i !== at && styles.away}>
          <Prose>{item.text}</Prose>
        </View>
      ))}
    </Frame>
  );
}

export function AccordionOf({ items }: AccordionView) {
  const theme = useTheme();
  const [shown, setShown] = useState(() => items.map((item) => item.open === true));
  return (
    <View style={styles.list}>
      {items.map((item, i) => (
        <View key={i} style={[styles.box, { borderColor: theme.line }]}>
          <Opener open={shown[i]!} onPress={() => setShown(shown.map((s, n) => (n === i ? !s : s)))}>
            <Line style={[styles.strong, styles.grow]}>{item.title}</Line>
          </Opener>
          <View style={!shown[i] && styles.away}>
            <Prose>{item.text}</Prose>
          </View>
        </View>
      ))}
    </View>
  );
}

/** A line that opens and closes what is under it. */
function Opener({ open, onPress, children }: { open: boolean; onPress: () => void; children: ReactNode }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ expanded: open }}
      onPress={onPress}
      style={styles.opener}
    >
      <Text style={[styles.arrow, { color: theme.muted }]}>{open ? "▾" : "▸"}</Text>
      {children}
    </Pressable>
  );
}

const SIGNS = { info: "ℹ︎", good: "✓", warning: "⚠︎", danger: "⛔︎", neutral: "💡" };

/** One thing not to miss. */
export function Callout({ tone = "info", title, text }: CalloutView) {
  const t = useTranslations("views.tones");
  const theme = useTheme();
  const ink = toneInk(theme, tone);
  return (
    <View style={[styles.callout, { backgroundColor: mix(ink, theme.surface, 0.1), borderColor: ink }]}>
      <Text accessibilityLabel={t(tone)} style={[styles.sign, { color: ink }]}>
        {SIGNS[tone]}
      </Text>
      <View style={[styles.grow, styles.tight]}>
        {title && <Line style={styles.strong}>{title}</Line>}
        <Prose>{text}</Prose>
      </View>
    </View>
  );
}

/** Options one under the other. */
export function Cards({ title, items }: CardsView) {
  const t = useTranslations("views");
  const theme = useTheme();
  return (
    <Frame title={title} bare>
      {items.map((item, i) => (
        <View key={i} style={[styles.box, styles.card, { borderColor: theme.line }]}>
          {item.picture && <FilePicture id={item.picture} alt="" />}
          <View style={styles.wrap}>
            <Line style={[styles.strong, styles.shrink]}>{item.title}</Line>
            {item.badge && <Tag tone={item.tone}>{item.badge}</Tag>}
          </View>
          {item.text && <Prose muted>{item.text}</Prose>}
          {item.facts && <FactList items={item.facts} />}
          {item.link && (
            <Link url={item.link} label={t("openTitle", { title: item.title })}>
              {`${siteOf(item.link)} ↗`}
            </Link>
          )}
        </View>
      ))}
    </Frame>
  );
}

function Link({ url, label, children }: { url: string; label?: string; children: string }) {
  const theme = useTheme();
  return (
    <Text
      accessibilityRole="link"
      accessibilityLabel={label}
      onPress={() => open(url)}
      style={[styles.link, { color: theme.accent }]}
    >
      {children}
    </Text>
  );
}

/** For and against. */
export function ProsCons({ title, pros, cons }: ProsConsView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const side = (name: "pros" | "cons", lines: string[], sign: string, color: string) => (
    <View style={styles.tight}>
      <Text accessibilityRole="header" style={[styles.strong, { color }]}>
        {t(name)}
      </Text>
      {lines.map((line, i) => (
        <View key={i} style={styles.said}>
          <Text style={[styles.strong, { color }]}>{sign}</Text>
          <Line style={styles.grow}>{line}</Line>
        </View>
      ))}
      {lines.length === 0 && <Small>{t("nothingThere")}</Small>}
    </View>
  );
  return (
    <Frame title={title}>
      {side("pros", pros, "+", theme.ok)}
      {side("cons", cons, "−", theme.danger)}
    </Frame>
  );
}

/** What is inside what; a branch opens and closes. */
export const TreeOf = ({ title, items }: TreeView) => (
  <Frame title={title}>
    <View>
      {items.map((item, i) => (
        <Limb key={i} item={item} />
      ))}
    </View>
  </Frame>
);

function Limb({ item }: { item: Branch }) {
  const theme = useTheme();
  const [shown, setShown] = useState(true);
  const words = (
    <View style={[styles.wrap, styles.grow]}>
      <Line>{item.label}</Line>
      {item.note && <Small>{item.note}</Small>}
    </View>
  );
  if (!item.items?.length) return <View style={styles.leaf}>{words}</View>;
  return (
    <View>
      <Opener open={shown} onPress={() => setShown(!shown)}>
        {words}
      </Opener>
      {shown && (
        <View style={[styles.limbs, { borderColor: theme.line }]}>
          {item.items.map((inner, i) => (
            <Limb key={i} item={inner} />
          ))}
        </View>
      )}
    </View>
  );
}

/** A month with a mark on its days, and what they are under it: a day is too small to write in. */
export function CalendarOf({ title, month, events }: CalendarView) {
  const theme = useTheme();
  const format = useFormatter();
  const locale = useLocale();
  const ordered = [...events].sort((a, b) =>
    `${a.date}${a.time ?? ""}`.localeCompare(`${b.date}${b.time ?? ""}`),
  );
  const of = month ?? ordered[0]!.date.slice(0, 7);
  const weeks = weeksOf(of, locale === "en" ? 0 : 1);
  const on = (day: string) => ordered.filter((e) => e.date <= day && day <= (e.until ?? e.date));
  const say = (day: string) =>
    format.dateTime(utc(day), { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" });
  const name = format.dateTime(utc(`${of}-01`), { month: "long", year: "numeric", timeZone: "UTC" });
  return (
    <Frame title={title ? `${title} · ${name}` : name}>
      <View importantForAccessibility="no-hide-descendants" accessibilityElementsHidden>
        <View style={styles.week}>
          {weeks[0]!.map((day) => (
            <Small key={day} style={styles.day}>
              {format.dateTime(utc(day), { weekday: "narrow", timeZone: "UTC" })}
            </Small>
          ))}
        </View>
        {weeks.map((week) => (
          <View key={week[0]} style={styles.week}>
            {week.map((day) => {
              const there = on(day);
              return (
                <View key={day} style={[styles.day, day.slice(0, 7) !== of && styles.pale]}>
                  <Text style={[styles.date, { color: theme.text }, there.length > 0 && styles.strong]}>
                    {Number(day.slice(8))}
                  </Text>
                  <View style={styles.marks}>
                    {there.slice(0, 3).map((e, i) => (
                      <View key={i} style={[styles.mark, { backgroundColor: toneInk(theme, e.tone) }]} />
                    ))}
                  </View>
                </View>
              );
            })}
          </View>
        ))}
      </View>
      {ordered.map((e, i) => (
        <View key={i} style={[styles.event, { borderColor: toneInk(theme, e.tone) }]}>
          <Small>
            {[e.until ? `${say(e.date)} – ${say(e.until)}` : say(e.date), e.time].filter(Boolean).join(" · ")}
          </Small>
          <Line>{e.title}</Line>
        </View>
      ))}
    </Frame>
  );
}

/** Cards in columns. */
export function Board({ title, columns }: BoardView) {
  const t = useTranslations("views");
  const theme = useTheme();
  return (
    <Frame title={title} bare>
      <ScrollView horizontal accessibilityLabel={title ?? t("board")} contentContainerStyle={styles.board}>
        {columns.map((column, c) => (
          <View key={c} style={[styles.column, { backgroundColor: theme.bg }]}>
            <View style={styles.between}>
              <Text accessibilityRole="header" style={[styles.strong, { color: theme.text }]}>
                {column.title}
              </Text>
              <Small>{column.items.length}</Small>
            </View>
            {column.items.map((item, i) => (
              <View
                key={i}
                style={[
                  styles.box,
                  styles.tight,
                  { borderColor: theme.line, backgroundColor: theme.surface },
                ]}
              >
                <Line style={styles.strong}>{item.title}</Line>
                {item.text && <Line style={[styles.note, { color: theme.muted }]}>{item.text}</Line>}
                {item.badge && <Tag tone={item.tone}>{item.badge}</Tag>}
              </View>
            ))}
            {column.items.length === 0 && <Small>{t("nothingThere")}</Small>}
          </View>
        ))}
      </ScrollView>
    </Frame>
  );
}

/** What changed between two texts, line by line. */
export function Diff({ title, before, after }: DiffView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const look = {
    same: { sign: " ", ink: theme.text, said: "" },
    added: { sign: "+", ink: theme.ok, said: `${t("added")}: ` },
    removed: { sign: "−", ink: theme.danger, said: `${t("removed")}: ` },
  };
  return (
    <Frame title={title ?? t("changes")} bare>
      <ScrollView horizontal style={[styles.box, styles.diff, { borderColor: theme.line }]}>
        <View>
          {diffLines(before, after).map((line, i) => {
            const { sign, ink, said } = look[line.kind];
            return (
              <Text
                key={i}
                accessibilityLabel={said + line.text}
                style={[
                  styles.code,
                  { color: ink },
                  line.kind !== "same" && { backgroundColor: mix(ink, theme.surface, 0.12) },
                ]}
              >
                {sign} {line.text || " "}
              </Text>
            );
          })}
        </View>
      </ScrollView>
    </Frame>
  );
}

/** Where what is said comes from. */
export function Sources({ items }: SourcesView) {
  const t = useTranslations("views");
  return (
    <Frame title={t("sources")}>
      {items.map((item, i) => (
        <View key={i} style={styles.said}>
          <Small>{i + 1}.</Small>
          <View style={styles.grow}>
            <Link url={item.url}>{item.title}</Link>
            <Small>{[siteOf(item.url), item.about].filter(Boolean).join(" · ")}</Small>
          </View>
        </View>
      ))}
    </Frame>
  );
}

const styles = StyleSheet.create({
  strong: { fontSize: 15, fontWeight: "600" },
  grow: { flex: 1 },
  shrink: { flexShrink: 1 },
  tight: { gap: 4 },
  list: { gap: 8 },
  away: { display: "none" },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8 },
  between: { flexDirection: "row", justifyContent: "space-between", gap: 8 },
  stop: { flexDirection: "row", gap: 10 },
  rail: { alignItems: "center" },
  way: { width: 2, flex: 1 },
  after: { paddingBottom: 14 },
  bullet: {
    width: 26,
    height: 26,
    borderRadius: 13,
    borderWidth: 1.5,
    alignItems: "center",
    justifyContent: "center",
  },
  number: { fontSize: 12, fontWeight: "600" },
  dot: { width: 12, height: 12, borderRadius: 6, marginTop: 4 },
  tab: { minHeight: 40, justifyContent: "center", paddingHorizontal: 12, borderBottomWidth: 2 },
  box: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, padding: 10 },
  card: { gap: 8 },
  opener: { minHeight: 36, flexDirection: "row", alignItems: "center", gap: 8 },
  arrow: { fontSize: 14, width: 14 },
  callout: {
    flexDirection: "row",
    gap: 10,
    borderRadius: 10,
    borderLeftWidth: 3,
    padding: 12,
  },
  sign: { fontSize: 16, lineHeight: 22 },
  link: { fontSize: 15, lineHeight: 22 },
  said: { flexDirection: "row", gap: 8 },
  leaf: { flexDirection: "row", paddingVertical: 4, paddingLeft: 22 },
  limbs: { marginLeft: 6, paddingLeft: 8, borderLeftWidth: 1 },
  week: { flexDirection: "row" },
  day: { flex: 1, alignItems: "center", textAlign: "center", paddingVertical: 4 },
  pale: { opacity: 0.35 },
  date: { fontSize: 14 },
  marks: { flexDirection: "row", gap: 2, height: 6, marginTop: 2 },
  mark: { width: 6, height: 6, borderRadius: 3 },
  event: { borderLeftWidth: 3, paddingLeft: 8 },
  board: { gap: 10 },
  column: { width: 230, borderRadius: 12, padding: 10, gap: 8 },
  note: { fontSize: 13, lineHeight: 18 },
  diff: { paddingHorizontal: 0 },
  code: { fontFamily: MONO, fontSize: 13, lineHeight: 20, paddingHorizontal: 10 },
});
