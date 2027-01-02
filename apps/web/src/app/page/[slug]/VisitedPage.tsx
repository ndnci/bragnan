"use client";

import "@/components/pages/pages.css";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useParams } from "next/navigation";
import { createElement, useMemo } from "react";
import { inOrder } from "@bragnan/client/grid";
import { configOf, isTileKind } from "@bragnan/client/pages";
import type { ChartLooks } from "@bragnan/client/tableChart";
import { scopeOf, type Worth } from "@bragnan/client/values";
import { AnswerValues } from "@/components/answer/context";
import { Outside } from "@/components/answer/outside";
import { Brand } from "@/components/BrandMark";
import { GuestLanguage } from "@/components/LanguageSelect";
import { Markdown } from "@/components/Markdown";
import { Behind, readyUrl } from "@/components/pages/Behind";
import { ShownData, useFill, usePageData } from "@/components/pages/data";
import { iconOf, PageMark, useTone } from "@/components/pages/meta";
import { heightOf, narrow, placed, useArea } from "@/components/pages/place";
import { Currencies } from "@/components/pages/Currencies";
import { CountdownTile, LinksTile, TilePicture, TimerTile, Weather } from "@/components/pages/small";
import { Checklist } from "@/components/pages/ListTiles";
import { MapTile } from "@/components/pages/MapTile";
import { QrTile } from "@/components/pages/QrTile";
import { TableRows } from "@/components/pages/TableTile";
import { BARE } from "@/components/pages/Tile";
import { Timeline } from "@/components/pages/TimelineTile";
import { ClockTile } from "@/components/pages/tiles";
import { DrawnChart } from "@/components/panels/tables/TableChart";
import { PublicDoor } from "@/components/PublicDoor";
import { api } from "@/lib/api";
import type { Cells, Field, Labels } from "@/lib/tables";

type Visited = Schemas["VisitedPage"];
type Tile = Schemas["PublicPageTile"];

/** What a copy holds of a table (`crates/pages/src/public.rs`): its rows, or what its chart counted. */
interface TableCopy {
  name: string;
  fields: Field[];
  rows?: Cells[];
  total?: number;
  labels?: Labels;
  chart?: ChartLooks;
  summary?: Schemas["TableSummary"];
}
const tableOf = (tile: Tile) => (tile.config as unknown as { table?: TableCopy }).table;

/** What its widgets name (ADR-0285), as it was when the page was put on the web. */
const valuesOf = (page: Visited): Worth[] =>
  Object.entries(page.shown.values ?? {}).map(([name, v]) => ({ ...v, name }));

/** A page on the web, for people without an account (ADR-0270). */
export function VisitedPage() {
  const { slug } = useParams<{ slug: string }>();
  return (
    <Outside.Provider value={true}>
      <PublicDoor
        slug={slug}
        what="public-page"
        open={async (body) => (await unwrap(api.POST("/api/v1/shared/page", { body }))).page}
        titleOf={(page) => page.shown.name}
      >
        {(page) => (
          <ShownData values={valuesOf(page)}>
            <Opened page={page} />
          </ShownData>
        )}
      </PublicDoor>
    </Outside.Provider>
  );
}

function Opened({ page }: { page: Visited }) {
  const t = useTranslations("publicApp");
  const format = useFormatter();
  const tone = useTone();
  const { area, width, wide, unit } = useArea();
  const { shown } = page;
  const src = shown.picture?.ready ? readyUrl(shown.picture.ready) : page.behind;
  return (
    <div
      className="mx-auto flex min-h-dvh w-full max-w-[1500px] flex-col gap-5 px-8 py-6 max-sm:px-4"
      style={tone(shown.colour)}
      data-behind={src ? true : undefined}
    >
      {src && shown.picture && <Behind src={src} looks={shown.picture} />}
      <header className="page-over flex items-center gap-3">
        <PageMark page={{ icon: shown.icon, colour: shown.colour }} size={40} />
        <h1
          className="m-0 min-w-0 flex-1 text-[22px] font-medium tracking-[-0.4px] [overflow-wrap:anywhere]"
          dir="auto"
        >
          {shown.name}
        </h1>
        <GuestLanguage />
      </header>
      <main className="flex-1">
        <div
          ref={area}
          className="page-tiles"
          data-wide={wide || undefined}
          style={wide ? { height: heightOf(shown.tiles) } : undefined}
        >
          {width > 0 &&
            inOrder(shown.tiles).map((tile) => (
              <Shown key={tile.id} tile={tile} page={page} style={wide ? placed(tile, unit) : narrow(tile)} />
            ))}
        </div>
      </main>
      <footer className="page-over flex flex-wrap items-center justify-between gap-3 border-t border-line pt-4 text-xs text-muted">
        <span>
          {t("updated", {
            at: format.dateTime(new Date(page.copied_at), { dateStyle: "long", timeStyle: "short" }),
          })}{" "}
          {t("note")}
        </span>
        <Brand />
      </footer>
    </div>
  );
}

function Shown({ tile, page, style }: { tile: Tile; page: Visited; style: React.CSSProperties }) {
  const t = useTranslations("pages.kinds");
  const tone = useTone();
  const kind = isTileKind(tile.kind) ? t(`${tile.kind}.name`) : t("unknown.name");
  const fill = useFill();
  const name =
    (tile.title && fill.plain(tile.title)) || (tableOf(tile)?.name ?? configOf(tile.config).place ?? kind);
  // One that says what it is by itself has no title, unless its owner gave one.
  const bare = !tile.title && (BARE.includes(tile.kind) || tile.kind === "answer");
  return (
    <section
      aria-label={name}
      className="page-tile"
      data-testid="page-tile"
      data-kind={tile.kind}
      style={{ ...style, ...tone(tile.colour) }}
    >
      {bare ? (
        <div className="h-2.5 flex-none" />
      ) : (
        <div className="page-tile-head">
          {createElement(iconOf(tile.kind), {
            size: 16,
            stroke: 1.7,
            className: "shrink-0 text-accent",
            "aria-hidden": true,
          })}
          <h2 className="m-0 min-w-0 flex-1 truncate text-[13.5px] font-medium" dir="auto">
            {name}
          </h2>
        </div>
      )}
      <div className="page-tile-body">
        <Body tile={tile} page={page} />
      </div>
    </section>
  );
}

function Body({ tile, page }: { tile: Tile; page: Visited }) {
  const t = useTranslations("pages.public");
  const config = configOf(tile.config);
  const fill = useFill();
  const { values } = usePageData();
  const given = useMemo(() => scopeOf(values, config.follows ?? []), [values, config.follows]);
  switch (tile.kind) {
    case "answer":
      return (
        <AnswerValues id="" asking={false} written over given={given}>
          <Markdown views source={config.text ?? ""} className="answer-text" />
        </AnswerValues>
      );
    case "note":
      return <Markdown source={fill.markdown(config.text ?? "")} className="answer-text" />;
    case "table":
    case "chart": {
      const table = tableOf(tile);
      if (table?.chart && table.summary)
        return <DrawnChart fields={table.fields} config={table.chart} summary={table.summary} />;
      return table?.rows ? (
        <TableRows
          fields={table.fields}
          rows={table.rows.map((cells, i) => ({ id: `${i}`, cells }))}
          total={table.total ?? table.rows.length}
          labels={table.labels ?? {}}
        />
      ) : null;
    }
    case "clock":
      return <ClockTile zone={config.zone} symbol={config.symbol} />;
    case "weather": {
      const weather = page.weather[tile.id];
      return weather ? (
        <Weather weather={weather} unit={config.unit} />
      ) : (
        <p className="m-0 text-sm text-muted">{t("noWeather")}</p>
      );
    }
    case "currencies":
      return page.rates ? (
        <Currencies config={config} rates={page.rates} />
      ) : (
        <p className="m-0 text-sm text-muted">{t("noRates")}</p>
      );
    case "map":
      return <MapTile config={config} />;
    case "timeline":
      return <Timeline config={config} />;
    case "checklist":
      return <Checklist config={config} />;
    case "qr":
      return <QrTile text={fill.plain(config.text ?? "")} />;
    case "links":
      return <LinksTile links={config.links ?? []} />;
    case "countdown":
      return config.day ? <CountdownTile day={config.day} symbol={config.symbol} /> : null;
    case "timer":
      return <TimerTile id={tile.id} minutes={config.minutes ?? 25} symbol={config.symbol} />;
    case "image": {
      const src = page.pictures[tile.id];
      return src ? <TilePicture src={src} alt={tile.title ? fill.plain(tile.title) : ""} /> : null;
    }
    default:
      return null;
  }
}
