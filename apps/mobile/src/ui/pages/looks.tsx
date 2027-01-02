/** How a page and its tiles look (ADR-0260): their marks, their colour, and a page in small. */
import { Pressable, StyleSheet, useColorScheme, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useLocale, useTranslations } from "use-intl";
import { useQuery } from "@tanstack/react-query";
import { ACCENTS, accentOn } from "@bragnan/client/accents";
import { COLUMNS, type Place } from "@bragnan/client/grid";
import { configOf, firstWords, isTileKind, WEEK_DAYS, whenOf, type TileKind } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import type { PictureLooks } from "@bragnan/client/pagePicture";
import { cityOf } from "@bragnan/client/timeZone";
import { placeOf } from "@bragnan/client/values";
import { unwrap } from "@bragnan/sdk";
import type { Page, PageTile } from "@/pages";
import { useShared } from "@/spaces";
import { useApi, useApp } from "@/state";
import { Icon, type IconName } from "../icons";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { Behind } from "./Behind";
import { useFill, usePageData } from "./data";
import { SYMBOLS } from "./symbols";

export const TILE_ICONS: Record<TileKind, IconName> = {
  answer: "spark",
  note: "text",
  table: "table",
  form: "form",
  chart: "chart",
  values: "data",
  map: "place",
  timeline: "timeline",
  checklist: "checklist",
  poll: "compare",
  buttons: "point",
  habits: "habits",
  turns: "people",
  album: "picture",
  memories: "once",
  app: "apps",
  agenda: "calendar",
  tasks: "tasks",
  inbox: "bell",
  automations: "repeat",
  brief: "sunrise",
  written: "refreshDot",
  space: "chat",
  clock: "clock",
  ask: "ask",
  requests: "history",
  files: "files",
  folder: "files",
  file: "file",
  mail: "mail",
  reminders: "alarm",
  birthdays: "cake",
  goals: "goal",
  month: "month",
  weather: "sun",
  currencies: "exchange",
  links: "link",
  qr: "qr",
  countdown: "hourglass",
  timer: "stopwatch",
  image: "picture",
  media: "play",
  scene: "cube",
  news: "rss",
  devices: "smartHome",
  site: "web",
  html: "code",
  spending: "budget",
  health: "heartbeat",
  bank: "bank",
  server: "computer",
  terminal: "terminal",
};
export const iconOf = (kind: string): IconName => (isTileKind(kind) ? TILE_ICONS[kind] : "puzzle");

/** The colour that was chosen, as this screen shows it; without one, that of what is around. */
export function useTone() {
  const theme = useTheme();
  const page = useColorScheme() === "dark" ? "dark" : "light";
  return (colour: string | null | undefined, around: string = theme.accent): string => {
    const accent = ACCENTS.find((a) => a.id === colour);
    return accent ? accentOn(accent, page) : around;
  };
}

export function Symbol({
  name,
  color,
  size,
}: {
  name: string | null | undefined;
  color: string;
  size: number;
}) {
  const drawn = name ? SYMBOLS[name] : undefined;
  if (!drawn) return <Icon name="pages" color={color} size={size} />;
  return (
    <Svg width={size} height={size} viewBox="0 0 24 24" fill="none">
      {drawn.map((d) => (
        <Path key={d} d={d} stroke={color} strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" />
      ))}
    </Svg>
  );
}

/** The mark of a page: its symbol, in its colour. */
export function PageMark({ page, size = 36 }: { page: Pick<Page, "icon" | "colour">; size?: number }) {
  const theme = useTheme();
  const tone = useTone()(page.colour);
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 3.2,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: mix(tone, theme.surface, 0.14),
      }}
    >
      <Symbol name={page.icon} color={tone} size={size * 0.55} />
    </View>
  );
}

/** The apps that are installed here: a version of them has a screen, which only the web app opens. */
export function useInstalled() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({ queryKey: ["apps", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/apps")) });
}

export function useTables() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["tables", instance?.id, "list"],
    queryFn: () => unwrap(api.GET("/api/v1/tables", { params: { query: { archived: false } } })),
  });
}

/** A text an app gives in several languages. */
export const localized = (texts: Record<string, string>, locale: string): string =>
  texts[locale] ?? texts.en ?? Object.values(texts)[0] ?? "";

/** What a widget is called: by the person, or by what it shows. */
export function useTileName() {
  const t = useTranslations("shared.pages.kinds");
  const tw = useTranslations("shared.pages.when");
  const locale = useLocale();
  const tables = useTables().data;
  const apps = useInstalled().data?.apps;
  const spaces = useShared()?.spaces;
  const fill = useFill();
  const { values } = usePageData();
  return (tile: Pick<PageTile, "kind" | "title" | "config">): string => {
    if (tile.title) return fill.plain(tile.title);
    if (!isTileKind(tile.kind)) return t("unknown.name");
    const config = configOf(tile.config);
    const table = tables?.find((x) => x.id === config.table_id);
    if (table && !config.steps?.length) return table.name;
    const app = apps?.find((x) => x.app_id === config.app);
    if (app) return localized(app.name as Record<string, string>, locale);
    // The words of a QR code are under it.
    const words = tile.kind === "qr" ? "" : firstWords(fill.plain(config.text ?? ""), 40);
    if (words) return words;
    const space = spaces?.find((w) => w.id === config.space_id);
    if (space) return space.name;
    if (tile.kind === "site" && config.url) return siteOf(config.url);
    // One value alone is called by its own name.
    if (config.values?.length === 1) {
      const label = values.find((v) => v.name === config.values?.[0])?.label;
      if (label) return label;
    }
    if (config.place_value) {
      const place = placeOf(values.find((v) => v.name === config.place_value)?.value);
      if (place) return place.name;
    }
    if (config.zone) return cityOf(config.zone);
    if (config.place) return config.place;
    const when = whenOf(config);
    if (when) return `${t(`${tile.kind}.name`)} · ${tw(when, { days: WEEK_DAYS })}`;
    return t(`${tile.kind}.name`);
  };
}

/** Rows in the picture: a longer page is cut, a shorter one leaves room under it. */
const ROWS = 12;

/** A page in small: its tiles where they are on a wide screen, with their mark. What it shows is said beside it. */
export function Miniature({
  tiles,
  colour,
  behind,
}: {
  tiles: readonly (Place & { kind: string; colour?: string | null })[];
  colour?: string | null;
  /** The picture it has behind it. */
  behind?: { path: string; looks: PictureLooks };
}) {
  const theme = useTheme();
  const tone = useTone();
  const around = tone(colour);
  return (
    <View
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={[styles.miniature, { backgroundColor: mix(around, theme.bg, 0.1) }]}
    >
      {behind && <Behind small {...behind} />}
      {tiles.length === 0 && !behind && (
        <View style={[styles.nothing, { borderColor: mix(around, theme.line, 0.45) }]}>
          <View style={[styles.plus, { backgroundColor: mix(around, theme.surface, 0.16) }]}>
            <Icon name="plus" color={around} size={16} width={2} />
          </View>
        </View>
      )}
      {tiles
        .filter((t) => t.y < ROWS)
        .map((tile) => {
          const ink = tone(tile.colour, around);
          return (
            <View
              key={tile.id}
              style={{
                position: "absolute",
                start: `${(tile.x / COLUMNS) * 100}%`,
                top: `${(tile.y / ROWS) * 100}%`,
                width: `${(tile.w / COLUMNS) * 100}%`,
                height: `${(tile.h / ROWS) * 100}%`,
                padding: 2.5,
              }}
            >
              <View style={[styles.small, { backgroundColor: theme.surface, borderColor: theme.line }]}>
                <Icon name={iconOf(tile.kind)} color={ink} size={11} width={2} />
                <View style={[styles.words, { backgroundColor: mix(ink, theme.surface, 0.35) }]} />
              </View>
            </View>
          );
        })}
    </View>
  );
}

/** One of the ten colours of the interface (ADR-0258), or that of what is around it. */
export function ColourChoice({
  label,
  colour,
  onChange,
}: {
  label: string;
  colour: string | null;
  onChange: (colour: string | null) => void;
}) {
  const t = useTranslations("shared.accent.names");
  const tp = useTranslations("shared.pages.form");
  const theme = useTheme();
  const tone = useTone();
  return (
    <View style={styles.colours}>
      <Text style={{ color: theme.text, fontSize: 14, fontWeight: "500" }}>{label}</Text>
      <View accessibilityRole="radiogroup" accessibilityLabel={label} style={styles.swatches}>
        {[null, ...ACCENTS.map((a) => a.id)].map((id) => {
          const on = id === colour;
          return (
            <Pressable
              key={id ?? "none"}
              accessibilityRole="radio"
              accessibilityLabel={id ? t(id) : tp("noColour")}
              accessibilityState={{ checked: on }}
              onPress={() => onChange(id)}
              style={[styles.one, on && { borderColor: tone(id) }]}
            >
              <View
                style={[
                  styles.swatch,
                  id
                    ? { backgroundColor: tone(id) }
                    : { borderWidth: 1, borderColor: theme.line, backgroundColor: theme.surface },
                ]}
              >
                {on && <Icon name="check" size={16} width={3} color={id ? theme.accentText : theme.accent} />}
                {!on && !id && <Icon name="close" size={14} color={theme.muted} />}
              </View>
            </Pressable>
          );
        })}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  miniature: { aspectRatio: 1.9, borderRadius: 10, overflow: "hidden" },
  // Nothing on it yet: the place of what will be added.
  nothing: {
    flex: 1,
    margin: 6,
    borderWidth: 1.5,
    borderStyle: "dashed",
    borderRadius: 8,
    alignItems: "center",
    justifyContent: "center",
  },
  plus: { width: 28, height: 28, borderRadius: 14, alignItems: "center", justifyContent: "center" },
  small: { flex: 1, borderWidth: 1, borderRadius: 6, padding: 4, gap: 3, overflow: "hidden" },
  words: { height: 3, width: "62%", borderRadius: 2 },
  colours: { gap: 6 },
  swatches: { flexDirection: "row", flexWrap: "wrap", gap: 4 },
  one: {
    width: 44,
    height: 44,
    borderRadius: 22,
    borderWidth: 2,
    borderColor: "transparent",
    alignItems: "center",
    justifyContent: "center",
  },
  swatch: { width: 30, height: 30, borderRadius: 15, alignItems: "center", justifyContent: "center" },
});
