"use client";

import { useComputedColorScheme } from "@mantine/core";
import {
  IconAlarm,
  IconApps,
  IconArrowsExchange,
  IconBell,
  IconBuildingBank,
  IconCake,
  IconCalendar,
  IconCalendarCheck,
  IconCalendarMonth,
  IconChartBar,
  IconChartHistogram,
  IconChecklist,
  IconClock,
  IconCode,
  IconCoins,
  IconCube,
  IconClick,
  IconDatabase,
  IconFiles,
  IconFileSymlink,
  IconFolders,
  IconForms,
  IconHeartbeat,
  IconHistory,
  IconHourglass,
  IconLayoutDashboard,
  IconLibraryPhoto,
  IconLink,
  IconListCheck,
  IconMail,
  IconMap2,
  IconMessageQuestion,
  IconMessages,
  IconNote,
  IconPhoto,
  IconPhotoHeart,
  IconPlayerPlay,
  IconPuzzle,
  IconQrcode,
  IconRepeat,
  IconRss,
  IconServer,
  IconRefreshDot,
  IconSmartHome,
  IconSparkles,
  IconStopwatch,
  IconSun,
  IconSunrise,
  IconTable,
  IconTargetArrow,
  IconTerminal2,
  IconTimelineEvent,
  IconUsers,
  IconWorldWww,
  type Icon,
} from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import type { CSSProperties } from "react";
import { ACCENTS, accentOn } from "@bragnan/client/accents";
import { configOf, firstWords, isTileKind, WEEK_DAYS, whenOf, type TileKind } from "@bragnan/client/pages";
import { placeOf } from "@bragnan/client/values";
import { siteOf } from "@bragnan/client/views";
import { useApps, useMe } from "@/lib/api";
import type { Page, PageTile } from "@/lib/pages";
import { useTables } from "@/lib/tables";
import { SYMBOLS } from "@/lib/workspaces";
import { localized } from "../panels/apps/text";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { useFill, usePageData } from "./data";

export const TILE_ICONS: Record<TileKind, Icon> = {
  answer: IconSparkles,
  note: IconNote,
  table: IconTable,
  form: IconForms,
  chart: IconChartHistogram,
  values: IconDatabase,
  map: IconMap2,
  timeline: IconTimelineEvent,
  checklist: IconListCheck,
  poll: IconChartBar,
  habits: IconCalendarCheck,
  turns: IconUsers,
  buttons: IconClick,
  album: IconLibraryPhoto,
  memories: IconPhotoHeart,
  app: IconApps,
  agenda: IconCalendar,
  tasks: IconChecklist,
  inbox: IconBell,
  automations: IconRepeat,
  brief: IconSunrise,
  space: IconMessages,
  clock: IconClock,
  ask: IconMessageQuestion,
  requests: IconHistory,
  files: IconFiles,
  folder: IconFolders,
  file: IconFileSymlink,
  mail: IconMail,
  reminders: IconAlarm,
  birthdays: IconCake,
  goals: IconTargetArrow,
  month: IconCalendarMonth,
  weather: IconSun,
  currencies: IconArrowsExchange,
  links: IconLink,
  qr: IconQrcode,
  countdown: IconHourglass,
  timer: IconStopwatch,
  image: IconPhoto,
  media: IconPlayerPlay,
  scene: IconCube,
  written: IconRefreshDot,
  devices: IconSmartHome,
  news: IconRss,
  site: IconWorldWww,
  html: IconCode,
  spending: IconCoins,
  health: IconHeartbeat,
  bank: IconBuildingBank,
  server: IconServer,
  terminal: IconTerminal2,
};
export const iconOf = (kind: string): Icon => (isTileKind(kind) ? TILE_ICONS[kind] : IconPuzzle);

/** Those that say what they are by themselves have no title, unless the person gave one. */
export const BARE: readonly string[] = [
  "note",
  "clock",
  "ask",
  "timer",
  "image",
  "file",
  "media",
  "scene",
  "html",
  "month",
  "poll",
  "buttons",
];

/** What is inside takes the colour that was chosen for it; without one, that of what is around. */
export function useTone() {
  const theme = useComputedColorScheme("dark");
  return (colour: string | null | undefined): CSSProperties | undefined => {
    const accent = ACCENTS.find((a) => a.id === colour);
    return accent && ({ "--accent": accentOn(accent, theme) } as CSSProperties);
  };
}

/** The mark of a page: its symbol, in its colour. */
export function PageMark({ page, size = 36 }: { page: Pick<Page, "icon" | "colour">; size?: number }) {
  const Glyph = (page.icon && SYMBOLS[page.icon]) || IconLayoutDashboard;
  const tone = useTone();
  return (
    <span
      className="grid shrink-0 place-items-center rounded-xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent"
      style={{ width: size, height: size, ...tone(page.colour) }}
      aria-hidden="true"
    >
      <Glyph size={size * 0.52} stroke={1.6} />
    </span>
  );
}

/** What a tile is called: by the person, or by what it shows. */
export function useTileName() {
  const t = useTranslations("pages.kinds");
  const tw = useTranslations("pages.when");
  const locale = useLocale();
  const tables = useTables().data;
  const apps = useApps().data?.apps;
  const spaces = useMe().data?.workspaces;
  const workspace = useWorkspaceLabel();
  const fill = useFill();
  const { values } = usePageData();
  return (tile: Pick<PageTile, "kind" | "title" | "config">): string => {
    if (tile.title) return fill.plain(tile.title);
    if (!isTileKind(tile.kind)) return t("unknown.name");
    const config = configOf(tile.config);
    const table = tables?.find((x) => x.id === config.table_id);
    if (table && !config.steps?.length) return table.name;
    const app = apps?.find((x) => x.app_id === config.app);
    if (app) return localized(app.name, locale);
    if (tile.kind === "note" || tile.kind === "answer") {
      const words = firstWords(fill.plain(config.text ?? ""), 40);
      if (words) return words;
    }
    if (tile.kind === "turns" && config.text) return config.text;
    const space = spaces?.find((w) => w.id === config.space_id);
    if (space) return workspace(space);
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
    if (config.place) return config.place;
    if (config.zone) return config.zone.split("/").at(-1)!.replaceAll("_", " ");
    const when = whenOf(config);
    if (when) return `${t(`${tile.kind}.name`)} · ${tw(when, { days: WEEK_DAYS })}`;
    return t(`${tile.kind}.name`);
  };
}
