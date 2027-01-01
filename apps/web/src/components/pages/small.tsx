"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { useLocalStorage } from "@mantine/hooks";
import {
  IconCloud,
  IconCloudFog,
  IconCloudRain,
  IconCloudSnow,
  IconCloudStorm,
  IconDroplet,
  IconMoon,
  IconMoonStars,
  IconPhotoOff,
  IconPlayerPauseFilled,
  IconPlayerPlayFilled,
  IconRotateClockwise,
  IconSun,
  IconSunHigh,
  IconWind,
  type Icon,
} from "@tabler/icons-react";
import type { Schemas } from "@bragnan/sdk";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { createElement, useEffect, useRef, useState } from "react";
import { utc } from "@bragnan/client/calendar";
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
import { fileContentUrl, useFile, useWeather } from "@/lib/api";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { ServiceMark } from "../BrandLogo";
import { TileSkeleton } from "./Waiting";
import { Failed } from "./parts";
import { Symbolled } from "./Symbolled";

const SKY_ICONS: Record<Sky, Icon> = {
  clear: IconSun,
  fewClouds: IconSunHigh,
  clouds: IconCloud,
  fog: IconCloudFog,
  drizzle: IconDroplet,
  rain: IconCloudRain,
  snow: IconCloudSnow,
  showers: IconCloudRain,
  storm: IconCloudStorm,
};
function skyIcon(sky: Sky | null, daylight = true): Icon {
  if (sky === null) return IconCloud;
  if (!daylight && sky === "clear") return IconMoon;
  if (!daylight && sky === "fewClouds") return IconMoonStars;
  return SKY_ICONS[sky];
}

/** Now and the days to come, somewhere. */
export function WeatherTile({ config }: { config: TileConfig }) {
  const weather = useWeather(config.lat ?? 0, config.lon ?? 0);
  if (weather.isError && !weather.data) return <Failed error={weather.error} />;
  if (!weather.data) return <TileSkeleton kind="weather" />;
  return <Weather weather={weather.data} unit={config.unit} />;
}

export function Weather({ weather: w, unit }: { weather: Schemas["Weather"]; unit: TileConfig["unit"] }) {
  const t = useTranslations("pages.weather");
  const format = useFormatter();
  const as = (celsius: number) => `${format.number(degrees(celsius, unit))}°`;
  const sky = skyOf(w.code);
  return (
    <div className="flex h-full flex-col justify-between gap-3">
      <div className="flex items-center gap-3">
        {createElement(skyIcon(sky, w.daylight), {
          size: 44,
          stroke: 1.4,
          className: "shrink-0 text-accent",
          "aria-hidden": true,
        })}
        <div className="min-w-0 flex-1">
          <p className="m-0 text-[30px] font-semibold leading-none tabular-nums">{as(w.temperature)}</p>
          <p className="m-0 mt-1 truncate text-[13px] text-muted">
            {[sky && t(`sky.${sky}`), w.feels_like != null && t("feels", { degrees: as(w.feels_like) })]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        {w.wind != null && (
          <span
            className="flex shrink-0 items-center gap-1 text-xs text-muted"
            title={t("wind")}
            aria-label={t("wind")}
            role="img"
          >
            <IconWind size={15} aria-hidden="true" />
            {format.number(windIn(w.wind, unit), {
              style: "unit",
              unit: unit === "fahrenheit" ? "mile-per-hour" : "kilometer-per-hour",
            })}
          </span>
        )}
      </div>
      <ul className="page-weather-days">
        {w.days.map((d, i) => {
          const that = skyOf(d.code);
          return (
            <li key={d.day}>
              <span className="text-muted">
                {i === 0 ? t("today") : format.dateTime(utc(d.day), { weekday: "short", timeZone: "UTC" })}
              </span>
              {createElement(skyIcon(that), {
                size: 19,
                stroke: 1.5,
                className: "text-accent",
                role: "img",
                "aria-label": that ? t(`sky.${that}`) : undefined,
                "aria-hidden": that ? undefined : true,
              })}
              <span className="tabular-nums">
                {d.high != null && as(d.high)}{" "}
                <span className="text-muted">{d.low != null && as(d.low)}</span>
              </span>
              {d.rain != null && d.rain >= 10 && (
                <span className="flex items-center text-[10.5px] text-muted" title={t("rain")}>
                  <IconDroplet size={10} aria-hidden="true" />
                  {format.number(d.rain / 100, { style: "percent" })}
                </span>
              )}
            </li>
          );
        })}
      </ul>
      <a
        className="self-end text-[10.5px] text-muted"
        href="https://open-meteo.com/"
        target="_blank"
        rel="noopener noreferrer"
      >
        {t("source")}
      </a>
    </div>
  );
}

/** Sites a click away. */
export function LinksTile({ links }: { links: TileLink[] }) {
  return (
    <ul className="page-links">
      {links.map((l, i) => (
        <li key={`${i}-${l.url}`}>
          <a href={l.url} target="_blank" rel="noopener noreferrer" title={l.url}>
            <ServiceMark name={l.name} size={34} />
            <span className="line-clamp-2" dir="auto">
              {l.name}
            </span>
          </a>
        </li>
      ))}
    </ul>
  );
}

/** The days left until a day, or gone by since. */
export function CountdownTile({ day, symbol }: { day: string; symbol?: string }) {
  const t = useTranslations("pages.countdown");
  const format = useFormatter();
  const tz = useTimeZone();
  const left = daysTo(day, zonedParts(useNow({ updateInterval: 60_000 }), tz).date);
  return (
    <div className="page-clock">
      <Symbolled kind="countdown" symbol={symbol}>
        <time dateTime={day}>{left === 0 ? t("today") : format.number(Math.abs(left))}</time>
      </Symbolled>
      {left !== 0 && (
        <span className="text-[13px]">{t(left > 0 ? "left" : "gone", { days: Math.abs(left) })}</span>
      )}
      <span className="text-[13px] text-muted">
        {format.dateTime(utc(day), { dateStyle: "long", timeZone: "UTC" })}
      </span>
    </div>
  );
}

/** Two notes, made here: no file to fetch. */
function ring() {
  try {
    const audio = new AudioContext();
    for (const [i, note] of [880, 1174.7, 880, 1174.7].entries()) {
      const sound = audio.createOscillator();
      const volume = audio.createGain();
      const at = audio.currentTime + i * 0.28;
      sound.frequency.value = note;
      volume.gain.setValueAtTime(0.18, at);
      volume.gain.exponentialRampToValueAtTime(0.001, at + 0.26);
      sound.connect(volume).connect(audio.destination);
      sound.start(at);
      sound.stop(at + 0.26);
      if (i === 3) sound.onended = () => void audio.close();
    }
  } catch {
    // No sound here: what is on screen says it.
  }
}

/** `ends`: when it is over, while it runs. `left`: the seconds that stay, while it is held. */
type Running = { ends?: number; left?: number };

/** A timer: it goes on while the page is closed, and rings when it is open. */
export function TimerTile({ id, minutes, symbol }: { id: string; minutes: number; symbol?: string }) {
  const t = useTranslations("pages.timer");
  const whole = minutes * 60;
  const [state, setState] = useLocalStorage<Running>({ key: `bragnan.timer.${id}`, defaultValue: {} });
  const now = useNow({ updateInterval: 500 }).getTime();
  const left = state.ends ? (state.ends - now) / 1000 : (state.left ?? whole);
  const runs = !!state.ends && left > 0;
  const over = !!state.ends && left <= 0;
  const ran = useRef(false);
  useEffect(() => {
    if (over && ran.current) ring();
    ran.current = runs;
  }, [over, runs]);
  const begun = runs || over || state.left !== undefined;
  return (
    <div className="page-clock gap-1">
      <Symbolled kind="timer" symbol={symbol}>
        <time role="timer" data-over={over || undefined}>
          {clockOf(left)}
        </time>
      </Symbolled>
      <span aria-live="polite" className="text-[13px] font-medium text-accent">
        {over && t("over")}
      </span>
      <div className="flex items-center gap-2">
        {!over && (
          <Button
            size="compact-sm"
            variant={runs ? "default" : "filled"}
            leftSection={
              runs ? (
                <IconPlayerPauseFilled size={13} aria-hidden="true" />
              ) : (
                <IconPlayerPlayFilled size={13} aria-hidden="true" />
              )
            }
            onClick={() => setState(runs ? { left } : { ends: Date.now() + left * 1000 })}
          >
            {runs ? t("pause") : begun ? t("goOn") : t("start")}
          </Button>
        )}
        {begun && (
          <Tooltip label={t("again")}>
            <ActionIcon variant="default" size={28} aria-label={t("again")} onClick={() => setState({})}>
              <IconRotateClockwise size={15} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
      </div>
    </div>
  );
}

/** A picture of the person's files. */
export function ImageTile({ id, title }: { id: string; title: string | null }) {
  const file = useFile(id).data;
  return <TilePicture src={fileContentUrl(id)} alt={title ?? file?.name ?? ""} />;
}

export function TilePicture({ src, alt }: { src: string; alt: string }) {
  const t = useTranslations("pages.image");
  const [gone, setGone] = useState(false);
  if (gone)
    return (
      <p className="m-0 flex h-full items-center justify-center gap-2 text-sm text-muted">
        <IconPhotoOff size={18} aria-hidden="true" />
        {t("gone")}
      </p>
    );
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img
      className="page-image"
      src={src}
      alt={alt}
      loading="lazy"
      decoding="async"
      onError={() => setGone(true)}
    />
  );
}
