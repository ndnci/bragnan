"use client";

import { UnstyledButton } from "@mantine/core";
import { IconArrowUpRight, IconExternalLink, IconGripVertical } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, type DOMAttributes, type ReactNode } from "react";
import { configOf, isTileKind, siteAddress, whenOf } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import type { Page, PageTile } from "@/lib/pages";
import type { Route } from "@/lib/routes";
import { panelOfSection } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";
import { AnswerValues } from "../answer/context";
import { Markdown } from "../Markdown";
import { useFill } from "./data";
import { DayOf, Followed, PlaceOf } from "./follow";
import { FileTile, FolderTile } from "./files";
import { BARE, iconOf, useTileName } from "./meta";
import { AlbumTile } from "./AlbumTile";
import { AskTile } from "./AskTile";
import { BriefTile } from "./BriefTile";
import { ButtonsTile } from "./ButtonsTile";
import { ChartTile } from "./ChartTile";
import { DevicesTile } from "./DevicesTile";
import { HtmlTile, SiteTile } from "./EmbedTiles";
import { FormTile } from "./FormTile";
import { HabitsTile } from "./HabitsTile";
import { ChecklistTile, PollTile } from "./ListTiles";
import { MapTile } from "./MapTile";
import { MediaTile } from "./MediaTile";
import { MemoriesTile } from "./MemoriesTile";
import { NewsTile } from "./NewsTile";
import { QrTile } from "./QrTile";
import { SceneTile } from "./SceneTile";
import { SpaceTile } from "./SpaceTile";
import { AgendaTile, AppTile, AutomationsTile, ClockTile, InboxTile, TasksTile } from "./tiles";
import { ServerTile, TerminalTile } from "./server";
import { TableTile } from "./TableTile";
import { TimelineTile } from "./TimelineTile";
import { TurnsTile } from "./TurnsTile";
import { WrittenTile } from "./WrittenTile";
import { ValuesTile } from "./ValuesTile";
import { CurrenciesTile } from "./Currencies";
import { CountdownTile, ImageTile, LinksTile, TimerTile, WeatherTile } from "./small";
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

const section = (id: string): Route => ({ panel: panelOfSection(id), section: id });

/** The screen a widget is a part of. */
function placeOf(tile: PageTile): Route | null {
  const config = configOf(tile.config);
  switch (tile.kind) {
    case "answer":
      return config.run_id ? { panel: null, request: config.run_id } : null;
    case "table":
    case "chart":
    case "form":
    case "timeline":
      return config.table_id ? { panel: "tables", table: config.table_id, view: config.view_id } : null;
    case "app":
      return config.app ? { panel: "apps", app: config.app, open: true } : null;
    case "agenda":
      return { panel: "calendar" };
    case "tasks":
      return { panel: "tasks" };
    case "inbox":
      return { panel: null, inbox: true };
    case "automations":
      return { panel: "automations" };
    case "brief":
      return section("brief");
    case "space":
      return config.thread_id
        ? { panel: "spaces", thread: config.thread_id }
        : { panel: "spaces", space: config.space_id };
    case "requests":
      return { panel: "requests" };
    case "files":
    case "memories":
      return { panel: "files" };
    case "folder":
      return { panel: "files", folder: config.folder_id };
    case "file":
      return config.file_id
        ? { panel: "files", file: config.file_id }
        : { panel: "files", folder: config.folder_id };
    case "image":
    case "media":
    case "scene":
      return config.file_id ? { panel: "files", file: config.file_id } : null;
    case "goals":
      return { panel: "tasks", view: "goals" };
    case "month":
      return { panel: "calendar" };
    case "reminders":
      return { panel: null, inbox: true };
    case "birthdays":
      return { panel: "memory", tab: "people" };
    case "spending":
      return section("budgets");
    case "health":
      return section("healthData");
    case "bank":
      return section("bank");
    case "server":
      return section("server");
    case "terminal":
      return section("terminal");
    default:
      return null;
  }
}

export { BARE };

export function TileHead({
  tile,
  name,
  arranging,
  handlers,
  children,
}: {
  tile: PageTile;
  name: string;
  arranging: boolean;
  /** What moves it, held by its title. */
  handlers?: DOMAttributes<HTMLElement>;
  children?: ReactNode;
}) {
  const t = useTranslations("pages.tile");
  const tm = useTranslations("views.media");
  const go = useUi((s) => s.go);
  const place = placeOf(tile);
  const site = tile.kind === "site" ? siteAddress(configOf(tile.config).url ?? "") : null;
  if (!arranging && !tile.title && BARE.includes(tile.kind)) return <div className="h-2.5 flex-none" />;
  return (
    <div className="page-tile-head" data-move={handlers ? "" : undefined} {...handlers}>
      {handlers && <IconGripVertical size={16} className="-ms-1.5 shrink-0 text-muted" aria-hidden="true" />}
      {createElement(iconOf(tile.kind), {
        size: 16,
        stroke: 1.7,
        className: "shrink-0 text-accent",
        "aria-hidden": true,
      })}
      <h2 className="m-0 min-w-0 flex-1 truncate text-[13.5px] font-medium" dir="auto">
        {name}
      </h2>
      {children}
      {!arranging && site && (
        <a
          className="grid size-7 shrink-0 place-items-center rounded-lg text-muted hover:text-accent"
          href={site}
          target="_blank"
          rel="noopener noreferrer nofollow"
          aria-label={tm("open", { name: siteOf(site) })}
          title={tm("open", { name: siteOf(site) })}
        >
          <IconExternalLink size={15} aria-hidden="true" />
        </a>
      )}
      {!arranging && place && (
        <UnstyledButton
          className="grid size-7 shrink-0 place-items-center rounded-lg text-muted hover:text-accent"
          aria-label={t("open", { name })}
          title={t("open", { name })}
          onClick={() => go(place)}
        >
          <IconArrowUpRight size={16} aria-hidden="true" />
        </UnstyledButton>
      )}
    </div>
  );
}

export function TileBody({ page, tile }: { page: Page; tile: PageTile }) {
  const t = useTranslations("pages");
  const nameOf = useTileName();
  const config = configOf(tile.config);
  const fill = useFill();
  if (!isTileKind(tile.kind)) return <p className="m-0 text-sm text-muted">{t("kinds.unknown.about")}</p>;
  switch (tile.kind) {
    case "answer":
      return (
        // Read as it is under its request: what lives in it is read through that request (ADR-0138).
        <Followed names={config.follows}>
          {(given, change) => (
            <AnswerValues id={config.run_id ?? ""} asking={false} written over given={given} onGiven={change}>
              <Markdown views source={config.text ?? ""} className="answer-text" />
            </AnswerValues>
          )}
        </Followed>
      );
    case "note":
      return config.text ? (
        <Markdown source={fill.markdown(config.text)} className="answer-text" />
      ) : (
        <p className="m-0 text-sm text-muted">{t("tile.emptyNote")}</p>
      );
    case "table":
      return config.table_id ? (
        <TableTile id={config.table_id} view={config.view_id} where={config.where} />
      ) : null;
    case "chart":
      return config.table_id ? <ChartTile id={config.table_id} config={config} /> : null;
    case "written":
      return config.automation_id ? <WrittenTile id={config.automation_id} /> : null;
    case "devices":
      return <DevicesTile config={config} />;
    case "news":
      return <NewsTile page={page} tile={tile} />;
    case "site":
      return <SiteTile page={page} tile={tile} name={nameOf(tile)} />;
    case "html":
      return <HtmlTile page={page} tile={tile} name={nameOf(tile)} />;
    case "form":
      return config.table_id ? <FormTile config={config} id={config.table_id} /> : null;
    case "qr":
      return <QrTile text={fill.plain(config.text ?? "")} />;
    case "values":
      return <ValuesTile names={config.values ?? []} gauges={config.gauges} />;
    case "map":
      return <MapTile config={config} />;
    case "timeline":
      return <TimelineTile config={config} />;
    case "checklist":
      return <ChecklistTile page={page} tile={tile} config={config} />;
    case "poll":
      return <PollTile page={page} tile={tile} config={config} />;
    case "habits":
      return <HabitsTile page={page} tile={tile} config={config} />;
    case "turns":
      return <TurnsTile page={page} tile={tile} config={config} />;
    case "buttons":
      return <ButtonsTile buttons={config.buttons ?? []} />;
    case "album":
      return config.folder_id ? <AlbumTile folder={config.folder_id} /> : null;
    case "memories":
      return <MemoriesTile />;
    case "app":
      return config.app ? <AppTile appId={config.app} /> : null;
    case "agenda":
      return <AgendaTile when={whenOf(config)} />;
    case "tasks":
      return <TasksTile when={whenOf(config)} />;
    case "inbox":
      return <InboxTile />;
    case "automations":
      return <AutomationsTile />;
    case "brief":
      return <BriefTile />;
    case "space":
      return <SpaceTile id={tile.id} config={config} />;
    case "clock":
      return <ClockTile zone={config.zone} symbol={config.symbol} />;
    case "ask":
      return <AskTile id={tile.id} />;
    case "requests":
      return <RequestsTile />;
    case "files":
      return <FilesTile />;
    case "folder":
      return <FolderTile id={tile.id} config={config} />;
    case "file":
      return <FileTile config={config} />;
    case "mail":
      return <MailTile />;
    case "reminders":
      return <RemindersTile />;
    case "birthdays":
      return <BirthdaysTile />;
    case "goals":
      return <GoalsTile />;
    case "month":
      return <MonthTile />;
    case "weather":
      return <PlaceOf config={config}>{(found) => <WeatherTile config={found} />}</PlaceOf>;
    case "links":
      return <LinksTile links={config.links ?? []} />;
    case "currencies":
      return <CurrenciesTile config={config} />;
    case "countdown":
      return <DayOf config={config}>{(day) => <CountdownTile day={day} symbol={config.symbol} />}</DayOf>;
    case "timer":
      return <TimerTile id={tile.id} minutes={config.minutes ?? 25} symbol={config.symbol} />;
    case "image":
      return config.file_id ? (
        <ImageTile id={config.file_id} title={tile.title ? fill.plain(tile.title) : null} />
      ) : null;
    case "media":
      return <MediaTile config={config} title={tile.title ? fill.plain(tile.title) : null} />;
    case "scene":
      return config.file_id ? (
        <SceneTile id={config.file_id} title={tile.title ? fill.plain(tile.title) : null} />
      ) : null;
    case "spending":
      return <SpendingTile />;
    case "health":
      return <HealthTile />;
    case "bank":
      return <BankTile />;
    case "server":
      return <ServerTile />;
    case "terminal":
      return <TerminalTile />;
  }
}
