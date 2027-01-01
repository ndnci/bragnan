import { memo, useEffect, useEffectEvent, useMemo, useRef, useState, type ComponentRef } from "react";
import { Linking, Pressable, StyleSheet, useColorScheme, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import Svg, { Circle, G, Path, Polyline, Text as Ink } from "react-native-svg";
import { WebView } from "react-native-webview";
import { useLocale, useTranslations } from "use-intl";
import { mix } from "@bragnan/client/chart";
import {
  CREDIT,
  framed,
  MAPS,
  namesOf,
  placeLinks,
  project,
  shades,
  straight,
  wayLinks,
  WORLD,
  type World as Shapes,
} from "@bragnan/client/map";
import type { MapPoint, MapView, Measure } from "@bragnan/client/views";
import shapes from "@bragnan/client/world.json";
import { newsOf, PAGE, PATIENCE_MS, type Order } from "@bragnan/maps";
import { unwrap } from "@bragnan/sdk";
import { secureStore } from "@/secure";
import { useApi, useApp } from "@/state";
import { Text } from "@/ui/Text";
import { MenuSheet } from "../AnswerMenu";
import { Icon } from "../icons";
import { Notice } from "../kit";
import { useTheme } from "../theme";
import { useWrite } from "./context";
import { Act, Frame, Line, Small, useWidth } from "./parts";

const world = shapes as unknown as Shapes;
const opens = (url: string) => void Linking.openURL(url).catch(() => undefined);

/** Where the person is: blue on every map, unlike any place. */
const HERE = "#1a73e8";
/** Whether maps open on their streets on this phone: the person said yes once, knowing what it tells (ADR-0280). */
const KEY = "bragnan.map.streets";

/** Places on a map: drawn here at first, their streets once the person asks for them. */
export function MapOf({
  title,
  points = [],
  countries = [],
  way,
  here,
  ...measure
}: MapView & {
  /** Where the person is, when a page shows it (ADR-0288): it is no place of the list, nor a stop. */
  here?: MapPoint;
}) {
  const t = useTranslations("views");
  const tm = useTranslations("views.places");
  const api = useApi();
  const { instance, session, demo } = useApp();
  const me = useQuery({
    queryKey: ["me", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/me")),
    enabled: !demo,
  }).data;
  const theme = useTheme();
  const [wanted, setWanted] = useState(false);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<number>();
  const [opening, setOpening] = useState<MapPoint>();
  useEffect(() => {
    let here = true;
    void secureStore.get(KEY).then(
      (kept) => here && setWanted(kept === "1"),
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, []);
  const want = (on: boolean) => {
    setFailed(false);
    setWanted(on);
    void (on ? secureStore.set(KEY, "1") : secureStore.remove(KEY)).catch(() => undefined);
  };
  // An instance not updated yet says nothing of it, and has no such page.
  const streets =
    !!me?.features?.includes("maps") && !!session && (points.length > 0 || !!here) && countries.length === 0;
  const open = streets && wanted && !failed;
  const numbered = points.length > 1 && (open || !!way);
  return (
    <Frame title={title}>
      {open ? (
        <Streets
          url={session.instance.url}
          title={title ?? t("map")}
          points={points}
          here={here}
          way={!!way}
          chosen={chosen}
          onChoose={setChosen}
          onFail={() => setFailed(true)}
        />
      ) : (
        <World
          title={title}
          points={points}
          here={here}
          countries={countries}
          way={!!way}
          measure={measure}
        />
      )}
      {streets &&
        (open ? (
          <Act label={tm("drawing")} onPress={() => want(false)} />
        ) : (
          <>
            <Pressable
              accessibilityRole="button"
              accessibilityHint={tm("streetsAbout")}
              onPress={() => want(true)}
              style={[styles.see, { backgroundColor: theme.accent }]}
            >
              <Text style={[styles.strong, { color: theme.accentText }]}>{tm("streets")}</Text>
            </Pressable>
            {!failed && <Small>{tm("before")}</Small>}
          </>
        ))}
      {failed && <Notice tone="warn">{tm("failed")}</Notice>}
      {way && points.length > 1 && <WholeWay points={points} way={way} />}
      {points.map((p, i) => (
        <Place
          key={i}
          place={p}
          number={numbered ? i + 1 : undefined}
          chosen={open && chosen === i}
          onChoose={open ? () => setChosen(i) : undefined}
          onOpen={() => setOpening(p)}
        />
      ))}
      {!open && points.some((p) => p.address) && (
        <Act label={CREDIT.name} onPress={() => opens(CREDIT.url)} />
      )}
      <MenuSheet
        open={!!opening}
        title={tm("openIn")}
        groups={[
          {
            title: opening?.label,
            answers: (opening ? placeLinks(opening) : []).map(({ app, url }) => ({
              value: url,
              icon: "place" as const,
              name: MAPS[app],
            })),
          },
        ]}
        onClose={() => setOpening(undefined)}
        onPick={opens}
      />
    </Frame>
  );
}

/** How the stops go together, and the same way in the maps that take all of them. */
function WholeWay({ points, way }: { points: MapPoint[]; way: NonNullable<MapView["way"]> }) {
  const tm = useTranslations("views.places");
  const write = useWrite();
  const km = straight(points);
  return (
    <View style={styles.way}>
      <Line>
        {tm("way", { by: way, stops: points.length, km: write(km, { decimals: km < 10 ? 1 : 0 }) })}
      </Line>
      <View style={styles.acts}>
        {wayLinks(points, way).map(({ app, url }) => (
          <Act key={app} label={tm("wayIn", { app: MAPS[app] })} onPress={() => opens(url)} />
        ))}
      </View>
    </View>
  );
}

function Place({
  place,
  number,
  chosen,
  onChoose,
  onOpen,
}: {
  place: MapPoint;
  number?: number;
  chosen: boolean;
  onChoose?: () => void;
  onOpen: () => void;
}) {
  const t = useTranslations("views");
  const tm = useTranslations("views.places");
  const theme = useTheme();
  const write = useWrite();
  const { label, text, address, rating, link } = place;
  return (
    <View style={[styles.place, chosen && { backgroundColor: theme.accent + "1a" }]}>
      {number && (
        <View style={[styles.stop, { backgroundColor: theme.accent + "29" }]}>
          <Text style={[styles.number, { color: theme.accent }]}>{number}</Text>
        </View>
      )}
      <View style={styles.grow}>
        <View style={styles.name}>
          <Pressable disabled={!onChoose} onPress={onChoose} accessibilityRole={onChoose ? "button" : "text"}>
            <Text style={[styles.strong, { color: theme.text }]}>{label}</Text>
          </Pressable>
          {rating !== undefined && (
            <Text
              accessibilityLabel={t("of", { value: write(rating), max: 5 })}
              style={[styles.number, { color: theme.warn }]}
            >
              ★ {write(rating)}
            </Text>
          )}
        </View>
        {address && <Small>{address}</Small>}
        {text && <Line style={{ color: theme.muted }}>{text}</Line>}
        {link && <Act label={tm("page")} onPress={() => opens(link)} />}
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${tm("openIn")}: ${label}`}
        hitSlop={8}
        onPress={onOpen}
        style={styles.open}
      >
        <Icon name="link" color={theme.muted} size={18} />
      </Pressable>
    </View>
  );
}

/** The streets, in the page of the instance that the web app shows too: it holds the points, and nothing of the session. */
function Streets({
  url,
  title,
  points,
  here,
  way,
  chosen,
  onChoose,
  onFail,
}: {
  url: string;
  title: string;
  points: MapPoint[];
  here?: MapPoint;
  way: boolean;
  chosen?: number;
  onChoose: (point: number) => void;
  onFail: () => void;
}) {
  const tm = useTranslations("views.places");
  const language = useLocale();
  const dark = useColorScheme() === "dark";
  const web = useRef<ComponentRef<typeof WebView>>(null);
  const [ready, setReady] = useState(false);
  const show = JSON.stringify({
    show: {
      points: points.map(({ lat, lng, label }) => ({ lat, lng, label })),
      way,
      dark,
      language,
      words: {
        "Map.Title": title,
        "NavigationControl.ZoomIn": tm("closer"),
        "NavigationControl.ZoomOut": tm("farther"),
        "CooperativeGesturesHandler.MobileHelpText": tm("fingers"),
      },
    },
  } satisfies Order);
  const at = here ? { lat: here.lat, lng: here.lng, label: here.label } : null;
  const stand = JSON.stringify({ here: at } satisfies Order);
  const tell = (order: string) => web.current?.injectJavaScript(`window.bragnanMap(${order});true`);
  const late = useEffectEvent(onFail);
  useEffect(() => {
    if (ready) return;
    const over = setTimeout(late, PATIENCE_MS);
    return () => clearTimeout(over);
  }, [ready]);
  useEffect(() => {
    if (ready) tell(show);
  }, [ready, show]);
  // After the map: it moves without the map being drawn again.
  useEffect(() => {
    if (ready) tell(stand);
  }, [ready, show, stand]);
  useEffect(() => {
    if (ready && chosen !== undefined) tell(JSON.stringify({ go: chosen } satisfies Order));
  }, [ready, chosen]);
  const address = `${url.replace(/\/$/, "")}${PAGE}`;
  return (
    <WebView
      ref={web}
      source={{ uri: address }}
      originWhitelist={["https://*", "http://*"]}
      onShouldStartLoadWithRequest={(to) => {
        if (to.url === address) return true;
        // The credits of the map open in the person's browser.
        if (/^https:/.test(to.url)) opens(to.url);
        return false;
      }}
      onMessage={(e) => {
        const said = heard(e.nativeEvent.data);
        if (said?.news === "ready") setReady(true);
        else if (said?.news === "failed") onFail();
        else if (said?.news === "chosen") onChoose(said.point);
      }}
      onError={onFail}
      onHttpError={onFail}
      onRenderProcessGone={onFail}
      onContentProcessDidTerminate={onFail}
      setSupportMultipleWindows={false}
      allowFileAccess={false}
      domStorageEnabled={false}
      thirdPartyCookiesEnabled={false}
      sharedCookiesEnabled={false}
      incognito
      // Two fingers move the map; one scrolls the answer around it.
      nestedScrollEnabled
      style={styles.page}
      containerStyle={styles.streets}
    />
  );
}

function heard(data: string) {
  try {
    return newsOf(JSON.parse(data));
  } catch {
    return null;
  }
}

/** The countries a map has no word on: drawn once, whatever is over them. */
const Land = memo(function Land({ fill, stroke, line }: { fill: string; stroke: string; line: number }) {
  return Object.entries(world.shapes).map(([code, d]) => (
    <Path key={code} d={d} fill={fill} stroke={stroke} strokeWidth={line} />
  ));
});

/** The world, drawn on the phone: no map service learns what is looked at. */
function World({
  title,
  points,
  here,
  countries,
  way,
  measure,
}: {
  title?: string;
  points: MapPoint[];
  here?: MapPoint;
  countries: NonNullable<MapView["countries"]>;
  way: boolean;
  measure: Measure;
}) {
  const t = useTranslations("views");
  const locale = useLocale();
  const theme = useTheme();
  const write = useWrite();
  const [wide, onLayout] = useWidth();
  const [x, y, width, height] = useMemo(
    () => framed(here ? [...points, here] : points, countries, world),
    [points, here, countries],
  );
  const stand = here && project(here.lat, here.lng);
  const unit = width / (wide || 340);
  const labels = namesOf(points, [x, y, width, height], unit);
  const shade = shades(countries);
  const nameOf = useMemo(() => regionNames(locale), [locale]);
  const said = countries.map((c) =>
    [c.label ?? nameOf(c.code), c.value !== undefined && write(c.value, measure)].filter(Boolean).join(": "),
  );
  return (
    <>
      <View
        onLayout={onLayout}
        accessible
        accessibilityRole="image"
        accessibilityLabel={[title ?? t("map"), ...points.map((p) => p.label), here?.label, ...said]
          .filter(Boolean)
          .join(". ")}
        style={[styles.map, { aspectRatio: WORLD.width / WORLD.height, backgroundColor: theme.bg }]}
      >
        {wide > 0 && (
          <Svg
            width={wide}
            height={(wide * WORLD.height) / WORLD.width}
            viewBox={`${x} ${y} ${width} ${height}`}
          >
            <Land fill={theme.line} stroke={theme.surface} line={0.7 * unit} />
            {countries.map((c, i) => {
              const fill = mix(theme.chart[0]!, theme.surface, shade(c.value));
              const [shape, dot] = [world.shapes[c.code], world.dots[c.code]];
              if (shape)
                return <Path key={i} d={shape} fill={fill} stroke={theme.surface} strokeWidth={0.7 * unit} />;
              return dot && <Circle key={i} cx={dot[0]} cy={dot[1]} r={5 * unit} fill={fill} />;
            })}
            {way && points.length > 1 && (
              <Polyline
                points={points.map((p) => project(p.lat, p.lng).join(",")).join(" ")}
                fill="none"
                stroke={theme.accent}
                strokeWidth={2 * unit}
                strokeDasharray={[unit, 4 * unit]}
                strokeLinecap="round"
              />
            )}
            {points.map((p, i) => {
              const [cx, cy] = project(p.lat, p.lng);
              const label = labels[i];
              const before = !!label?.before;
              const name = {
                x: cx + (before ? -8 : 8) * unit,
                y: cy - 6 * unit,
                textAnchor: before ? ("end" as const) : ("start" as const),
                fontSize: 11.5 * unit,
                fontWeight: "600" as const,
                fill: theme.text,
              };
              return (
                <G key={i}>
                  <Circle cx={cx} cy={cy} r={10 * unit} fill={theme.accent} opacity={0.25} />
                  <Circle cx={cx} cy={cy} r={4.5 * unit} fill={theme.accent} />
                  {points.length <= 12 && label && (
                    <>
                      {/* A little of the background around the letters, under them. */}
                      <Ink {...name} stroke={theme.bg} strokeWidth={3 * unit} strokeLinejoin="round">
                        {label.text}
                      </Ink>
                      <Ink {...name}>{label.text}</Ink>
                    </>
                  )}
                </G>
              );
            })}
            {stand && (
              <G>
                <Circle cx={stand[0]} cy={stand[1]} r={10 * unit} fill={HERE} opacity={0.24} />
                <Circle
                  cx={stand[0]}
                  cy={stand[1]}
                  r={5 * unit}
                  fill={HERE}
                  stroke={theme.surface}
                  strokeWidth={2 * unit}
                />
              </G>
            )}
          </Svg>
        )}
      </View>
      {said.length > 0 && (
        <Small>
          {said.slice(0, 12).join(" · ")}
          {said.length > 12 ? "…" : ""}
        </Small>
      )}
    </>
  );
}

/** The name of a country from its code; the code itself where the phone does not know them. */
function regionNames(locale: string): (code: string) => string {
  try {
    const names = new Intl.DisplayNames(locale, { type: "region" });
    return (code) => names.of(code) ?? code;
  } catch {
    return (code) => code;
  }
}

const styles = StyleSheet.create({
  map: { width: "100%", overflow: "hidden", borderRadius: 8, direction: "ltr" },
  streets: { flex: 0, width: "100%", height: 320, borderRadius: 12, overflow: "hidden" },
  page: { backgroundColor: "transparent" },
  see: {
    minHeight: 40,
    alignSelf: "flex-start",
    justifyContent: "center",
    paddingHorizontal: 16,
    borderRadius: 12,
  },
  way: { gap: 2 },
  acts: { flexDirection: "row", flexWrap: "wrap", columnGap: 16 },
  place: { flexDirection: "row", gap: 10, padding: 6, borderRadius: 10 },
  name: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: 8 },
  stop: { width: 24, height: 24, borderRadius: 12, alignItems: "center", justifyContent: "center" },
  number: { fontSize: 12, fontWeight: "700" },
  open: { width: 32, height: 32, alignItems: "center", justifyContent: "center" },
  grow: { flex: 1, minWidth: 0 },
  strong: { fontSize: 14, fontWeight: "600" },
});
