/** The small widgets of a page (ADR-0260): the weather, shortcuts, a countdown, a timer, a picture. */
import { useEffect, useRef, useState } from "react";
import { Linking, StyleSheet, Vibration, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { utc } from "@bragnan/client/calendar";
import { localDay } from "@bragnan/client/health";
import {
  clockOf,
  daysTo,
  degrees,
  skyOf,
  windIn,
  type Sky,
  type TileConfig,
  type TileLink,
} from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { unwrap } from "@bragnan/sdk";
import { setTimer, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { Icon, type IconName } from "../icons";
import { Actions, Button, LinkText, Note } from "../kit";
import { Picture } from "../pictures";
import { SkeletonRows } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { Failed, Line, styles } from "./parts";
import { Symbolled } from "./Symbolled";

/** The server keeps what it read for as long. */
const WEATHER_READ_MS = 30 * 60_000;
const SOURCE = "https://open-meteo.com/";
const open = (url: string) => void Linking.openURL(url).catch(() => undefined);

const SKY_ICONS: Record<Sky, IconName> = {
  clear: "sun",
  fewClouds: "fewClouds",
  clouds: "cloud",
  fog: "fog",
  drizzle: "droplet",
  rain: "rain",
  snow: "snow",
  showers: "rain",
  storm: "storm",
};
function skyIcon(sky: Sky | null, daylight = true): IconName {
  if (sky === null) return "cloud";
  if (!daylight && sky === "clear") return "moon";
  if (!daylight && sky === "fewClouds") return "moonStars";
  return SKY_ICONS[sky];
}

/** Now and the days to come, somewhere. */
export function WeatherTile({ config, tone }: { config: TileConfig; tone: string }) {
  const t = useTranslations("shared.pages.weather");
  const theme = useTheme();
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const { lat = 0, lon = 0, unit } = config;
  const weather = useQuery({
    queryKey: ["weather", instance?.id, lat, lon],
    staleTime: WEATHER_READ_MS,
    queryFn: () => unwrap(api.GET("/api/v1/weather", { params: { query: { lat, lon } } })),
  });
  if (weather.isError && !weather.data) return <Failed error={weather.error} />;
  if (!weather.data) return <SkeletonRows />;
  const w = weather.data;
  const as = (celsius: number) => `${format.number(degrees(celsius, unit))}°`;
  const sky = skyOf(w.code);
  const wind =
    w.wind != null &&
    format.number(windIn(w.wind, unit), {
      style: "unit",
      unit: unit === "fahrenheit" ? "mile-per-hour" : "kilometer-per-hour",
    });
  return (
    <View style={own.weather}>
      <View style={own.now}>
        <Icon name={skyIcon(sky, w.daylight)} color={tone} size={46} width={1.4} />
        <View style={styles.said}>
          <Text style={[own.degrees, { color: theme.text }]}>{as(w.temperature)}</Text>
          <Note>
            {[sky && t(`sky.${sky}`), w.feels_like != null && t("feels", { degrees: as(w.feels_like) })]
              .filter(Boolean)
              .join(" · ")}
          </Note>
        </View>
        {wind && (
          <View accessible accessibilityLabel={`${t("wind")}: ${wind}`} style={own.wind}>
            <Icon name="wind" color={theme.muted} size={16} />
            <Text style={[styles.about, { color: theme.muted }]}>{wind}</Text>
          </View>
        )}
      </View>
      <View style={own.days}>
        {w.days.map((d, i) => {
          const that = skyOf(d.code);
          const day =
            i === 0 ? t("today") : format.dateTime(utc(d.day), { weekday: "short", timeZone: "UTC" });
          const rain =
            d.rain != null && d.rain >= 10 ? format.number(d.rain / 100, { style: "percent" }) : null;
          return (
            <View
              key={d.day}
              accessible
              accessibilityLabel={[
                day,
                that && t(`sky.${that}`),
                d.high != null && as(d.high),
                d.low != null && as(d.low),
                rain && `${t("rain")}: ${rain}`,
              ]
                .filter(Boolean)
                .join(", ")}
              style={own.day}
            >
              {/* "Today" is a long word in some languages, for a sixth of the width. */}
              <Text
                numberOfLines={1}
                adjustsFontSizeToFit
                minimumFontScale={0.6}
                style={[styles.about, { color: theme.muted }]}
              >
                {day}
              </Text>
              <Icon name={skyIcon(that)} color={tone} size={20} width={1.5} />
              <Text style={[styles.about, styles.strong, { color: theme.text }]}>
                {d.high != null && as(d.high)}
              </Text>
              <Text style={[styles.about, { color: theme.muted }]}>{d.low != null && as(d.low)}</Text>
              {rain && <Text style={[own.rain, { color: theme.muted }]}>{rain}</Text>}
            </View>
          );
        })}
      </View>
      <LinkText label={t("source")} onPress={() => open(SOURCE)} />
    </View>
  );
}

/** Sites a press away. */
export function LinksTile({ links, tone }: { links: TileLink[]; tone: string }) {
  return (
    <View>
      {links.map((l, i) => (
        <Line
          key={`${i}-${l.url}`}
          icon="web"
          tone={tone}
          name={l.name}
          about={siteOf(l.url) === l.name ? null : siteOf(l.url)}
          onPress={() => open(l.url)}
        />
      ))}
    </View>
  );
}

/** Looks at the time again, every so often. */
export function useTick(every: number, on = true) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    const each = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(each);
  }, [every, on]);
  return now;
}

/** The days left until a day, or gone by since. */
export function CountdownTile({ day, symbol, tone }: { day: string; symbol?: string; tone: string }) {
  const t = useTranslations("shared.pages.countdown");
  const theme = useTheme();
  const format = useFormatter();
  const left = daysTo(day, localDay(new Date(useTick(60_000))));
  return (
    <View style={styles.clock}>
      <Symbolled kind="countdown" symbol={symbol} tone={tone}>
        <Text style={[styles.time, { color: theme.text }]}>
          {left === 0 ? t("today") : format.number(Math.abs(left))}
        </Text>
      </Symbolled>
      {left !== 0 && <Note strong>{t(left > 0 ? "left" : "gone", { days: Math.abs(left) })}</Note>}
      <Note>{format.dateTime(utc(day), { dateStyle: "long", timeZone: "UTC" })}</Note>
    </View>
  );
}

/** A timer: it goes on while the app is closed, and the phone vibrates when the page is open. */
export function TimerTile({
  id,
  minutes,
  symbol,
  tone,
}: {
  id: string;
  minutes: number;
  symbol?: string;
  tone: string;
}) {
  const t = useTranslations("shared.pages.timer");
  const theme = useTheme();
  const state = useChoices()?.timers[id] ?? {};
  const now = useTick(500, !!state.ends);
  // The clock looked at last may be older than the press that started it.
  const left = state.ends ? Math.min((state.ends - now) / 1000, minutes * 60) : (state.left ?? minutes * 60);
  const runs = !!state.ends && left > 0;
  const over = !!state.ends && left <= 0;
  const ran = useRef(false);
  useEffect(() => {
    if (over && ran.current) Vibration.vibrate([0, 400, 200, 400, 200, 400]);
    ran.current = runs;
  }, [over, runs]);
  const begun = runs || over || state.left !== undefined;
  return (
    <View style={[styles.clock, styles.rows]}>
      <Symbolled kind="timer" symbol={symbol} tone={tone}>
        <Text accessibilityRole="timer" style={[styles.time, { color: over ? tone : theme.text }]}>
          {clockOf(left)}
        </Text>
      </Symbolled>
      {over && (
        <Text accessibilityLiveRegion="assertive" style={[styles.about, { color: tone }]}>
          {t("over")}
        </Text>
      )}
      <Actions>
        {!over && (
          <Button
            small
            kind={runs ? "neutral" : "primary"}
            icon={runs ? "pause" : "resume"}
            label={runs ? t("pause") : begun ? t("goOn") : t("start")}
            onPress={() => void setTimer(id, runs ? { left } : { ends: Date.now() + left * 1000 })}
          />
        )}
        {begun && (
          <Button
            small
            kind="neutral"
            icon="refresh"
            label={t("again")}
            onPress={() => void setTimer(id, null)}
          />
        )}
      </Actions>
    </View>
  );
}

/** A picture of the person's files, which says so once it is gone. */
export const ImageTile = ({ id, title }: { id: string; title: string | null }) => (
  <Picture picture={{ file: id, caption: title ?? undefined }} />
);

const own = StyleSheet.create({
  weather: { gap: 12 },
  now: { flexDirection: "row", alignItems: "center", gap: 12 },
  degrees: { fontSize: 32, lineHeight: 38, fontWeight: "600", fontVariant: ["tabular-nums"] },
  wind: { flexDirection: "row", alignItems: "center", gap: 4 },
  days: { flexDirection: "row", justifyContent: "space-between" },
  day: { flex: 1, alignItems: "center", gap: 3 },
  rain: { fontSize: 11, lineHeight: 14 },
});
