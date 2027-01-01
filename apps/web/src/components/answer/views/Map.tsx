"use client";

import "./views.css";
import { ActionIcon, Anchor, Button, Menu, Tooltip, UnstyledButton } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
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
  type MapLink,
  type World as Shapes,
} from "@bragnan/client/map";
import type { MapPoint, MapView, Measure } from "@bragnan/client/views";
import {
  IconBrandApple,
  IconBrandGoogleMaps,
  IconBrandWaze,
  IconExternalLink,
  IconMap2,
  IconRoute,
  IconStarFilled,
  IconWorld,
  type Icon,
} from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { useMe } from "@/lib/api";
import { useStreets } from "@/lib/streets";
import { Explained } from "../../Explain";
import { Notice } from "../../Notice";
import { Outside } from "../outside";
import { Frame, Line, Tag, useWrite } from "./parts";
import { StreetPage } from "./StreetPage";

/** What a map shows, and where the person is, when a page shows it (ADR-0288): it is no place of the list, nor a stop. */
type Mapped = MapView & { here?: MapPoint };

/** Places on a map: drawn here at first, their streets once the person asks for them (ADR-0280). */
export function MapOf(view: Mapped) {
  // Without an account, nobody says what this instance offers: the drawing.
  return useContext(Outside) ? <Drawn {...view} offered={false} /> : <Known {...view} />;
}

function Known(view: Mapped) {
  return <Drawn {...view} offered={!!useMe().data?.features?.includes("maps")} />;
}

function Drawn({
  title,
  points = [],
  countries = [],
  way,
  here,
  offered,
  ...measure
}: Mapped & { offered: boolean }) {
  const t = useTranslations("views");
  const tm = useTranslations("views.places");
  const [wanted, want] = useStreets();
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<number>();
  // Countries coloured by a value have nothing to do with streets.
  const streets = offered && (points.length > 0 || !!here) && countries.length === 0;
  const open = streets && wanted && !failed;
  const numbered = points.length > 1 && (open || !!way);
  // The streets are taller than the drawing, and what is pressed is under them: they come in sight.
  const streetsAt = useRef<HTMLDivElement>(null);
  const see = () => requestAnimationFrame(() => streetsAt.current?.scrollIntoView({ block: "nearest" }));
  return (
    <Frame title={title}>
      {open ? (
        <div ref={streetsAt}>
          <StreetPage
            title={title ?? t("map")}
            points={points}
            here={here}
            way={!!way}
            chosen={chosen}
            onChoose={setChosen}
            onFail={() => setFailed(true)}
          />
        </div>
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
      {streets && (
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1">
          {open ? (
            <Explained info={tm("drawingAbout")}>
              <Button size="compact-xs" variant="subtle" color="gray" onClick={() => want(false)}>
                {tm("drawing")}
              </Button>
            </Explained>
          ) : (
            <Explained info={tm("streetsAbout")}>
              <Button
                size="xs"
                variant="light"
                leftSection={<IconMap2 size={15} aria-hidden="true" />}
                onClick={() => {
                  setFailed(false);
                  want(true);
                  see();
                }}
              >
                {tm("streets")}
              </Button>
            </Explained>
          )}
          {!open && !failed && (
            <span className="min-w-0 flex-1 basis-56 text-xs text-muted">{tm("before")}</span>
          )}
        </div>
      )}
      {failed && (
        <Notice tone="warn" className="mt-2">
          {tm("failed")}
        </Notice>
      )}
      {way && points.length > 1 && <WholeWay points={points} way={way} />}
      {points.length > 0 && (
        <ul className="view-places">
          {points.map((p, i) => (
            <Place
              key={i}
              place={p}
              number={numbered ? i + 1 : undefined}
              chosen={open && chosen === i}
              onChoose={
                open
                  ? () => {
                      setChosen(i);
                      see();
                    }
                  : undefined
              }
            />
          ))}
        </ul>
      )}
      {!open && points.some((p) => p.address) && (
        <Anchor
          href={CREDIT.url}
          target="_blank"
          rel="noopener noreferrer nofollow"
          c="dimmed"
          className="mt-2 inline-block text-xs"
        >
          {CREDIT.name}
        </Anchor>
      )}
    </Frame>
  );
}

/** How the stops go together, and the same way in the maps that take all of them. */
function WholeWay({ points, way }: { points: MapPoint[]; way: NonNullable<MapView["way"]> }) {
  const tm = useTranslations("views.places");
  const write = useWrite();
  const km = straight(points);
  const links = wayLinks(points, way);
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2">
      <span className="flex items-center gap-2 text-sm">
        <IconRoute size={16} className="shrink-0 text-accent" aria-hidden="true" />
        {tm("way", { by: way, stops: points.length, km: write(km, { decimals: km < 10 ? 1 : 0 }) })}
      </span>
      {links.map(({ app, url }) => {
        const Mark = MARKS[app];
        return (
          <Explained key={app} info={tm("wayInAbout", { app: MAPS[app] })}>
            <Button
              component="a"
              href={url}
              target="_blank"
              rel="noopener noreferrer nofollow"
              size="compact-sm"
              variant="default"
              leftSection={<Mark size={14} aria-hidden="true" />}
            >
              {tm("wayIn", { app: MAPS[app] })}
            </Button>
          </Explained>
        );
      })}
    </div>
  );
}

const MARKS: Record<MapLink["app"], Icon> = {
  google: IconBrandGoogleMaps,
  apple: IconBrandApple,
  waze: IconBrandWaze,
  osm: IconWorld,
};

function Place({
  place,
  number,
  chosen,
  onChoose,
}: {
  place: MapPoint;
  number?: number;
  chosen: boolean;
  onChoose?: () => void;
}) {
  const t = useTranslations("views");
  const tm = useTranslations("views.places");
  const write = useWrite();
  const { label, text, address, rating, link } = place;
  const name = <strong className="font-medium">{label}</strong>;
  return (
    <li data-chosen={chosen || undefined}>
      {number && (
        <span className="view-stop" aria-hidden="true">
          {number}
        </span>
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="flex flex-wrap items-center gap-x-2">
          {onChoose ? (
            <UnstyledButton className="text-start [font:inherit] hover:underline" onClick={onChoose}>
              {name}
            </UnstyledButton>
          ) : (
            name
          )}
          {rating !== undefined && (
            <Tag tone="warning">
              <span
                className="inline-flex items-center gap-1"
                aria-label={t("of", { value: write(rating), max: 5 })}
              >
                <IconStarFilled size={11} aria-hidden="true" />
                {write(rating)}
              </span>
            </Tag>
          )}
        </span>
        {address && <span className="text-xs text-muted">{address}</span>}
        {text && (
          <span className="text-sm text-muted">
            <Line>{text}</Line>
          </span>
        )}
        {link && (
          <Anchor href={link} target="_blank" rel="noopener noreferrer nofollow" className="text-xs">
            {tm("page")}
          </Anchor>
        )}
      </div>
      <Menu position="bottom-end" withinPortal>
        <Menu.Target>
          <Tooltip label={tm("openIn")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={`${tm("openIn")}: ${label}`}
              data-does={tm("openIn")}
            >
              <IconExternalLink size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </Menu.Target>
        <Menu.Dropdown>
          <Menu.Label>{tm("openIn")}</Menu.Label>
          {placeLinks(place).map(({ app, url }) => {
            const Mark = MARKS[app];
            return (
              <Menu.Item
                key={app}
                component="a"
                href={url}
                target="_blank"
                rel="noopener noreferrer nofollow"
                leftSection={<Mark size={15} aria-hidden="true" />}
              >
                {MAPS[app]}
              </Menu.Item>
            );
          })}
        </Menu.Dropdown>
      </Menu>
    </li>
  );
}

/** The world, drawn here: no map service learns what is looked at. */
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
  const write = useWrite();
  const [world, setWorld] = useState<Shapes | null>(null);
  useEffect(() => {
    let here = true;
    void import("@bragnan/client/world.json").then(
      (m) => here && setWorld(m.default as Shapes),
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, []);
  const names = useMemo(() => new Intl.DisplayNames(locale, { type: "region" }), [locale]);
  const placed = points.map((p) => ({ ...p, at: project(p.lat, p.lng) }));

  // The part of the world that matters, in the shape of the frame.
  const [x, y, width, height] = useMemo(
    () => framed(here ? [...points, here] : points, countries, world),
    [points, here, countries, world],
  );
  const stand = here && project(here.lat, here.lng);
  // Dots and names keep their size on the screen, whatever the part of the world and the width.
  const { ref, width: wide } = useElementSize<HTMLDivElement>();
  const unit = width / (wide || 640);
  const labels = namesOf(points, [x, y, width, height], unit);

  const shade = shades(countries);
  const said = new Map(
    countries.map((c) => [
      c.code,
      [c.label ?? names.of(c.code), c.value !== undefined && write(c.value, measure)]
        .filter(Boolean)
        .join(": "),
    ]),
  );
  const fill = (code: string) => {
    const country = countries.find((c) => c.code === code);
    return country
      ? `color-mix(in srgb, var(--chart-1) ${Math.round(shade(country.value) * 100)}%, var(--surface))`
      : undefined;
  };

  return (
    <>
      <div ref={ref}>
        <svg
          viewBox={`${x} ${y} ${width} ${height}`}
          className="view-map"
          role="group"
          aria-label={title ?? t("map")}
          strokeWidth={0.7 * unit}
        >
          {world &&
            Object.entries(world.shapes).map(([code, d]) =>
              said.has(code) ? (
                <Tooltip.Floating key={code} label={said.get(code)}>
                  <path d={d} style={{ fill: fill(code) }} role="img" aria-label={said.get(code)} />
                </Tooltip.Floating>
              ) : (
                <path key={code} d={d} />
              ),
            )}
          {world &&
            countries.map(({ code }) => {
              const dot = world.dots[code];
              return (
                dot && (
                  <Tooltip.Floating key={code} label={said.get(code)}>
                    <circle
                      cx={dot[0]}
                      cy={dot[1]}
                      r={5 * unit}
                      style={{ fill: fill(code) }}
                      role="img"
                      aria-label={said.get(code)}
                    />
                  </Tooltip.Floating>
                )
              );
            })}
          {way && placed.length > 1 && (
            <polyline
              points={placed.map((p) => p.at.join(",")).join(" ")}
              fill="none"
              stroke="var(--accent)"
              strokeWidth={2 * unit}
              strokeDasharray={`${unit} ${4 * unit}`}
              strokeLinecap="round"
            />
          )}
          {placed.map((p, i) => (
            <Tooltip.Floating key={i} label={p.label}>
              <g className="view-point">
                <circle cx={p.at[0]} cy={p.at[1]} r={11 * unit} />
                <circle cx={p.at[0]} cy={p.at[1]} r={5 * unit} />
                {placed.length <= 12 && labels[i] && (
                  <text
                    x={p.at[0] + (labels[i].before ? -9 : 9) * unit}
                    y={p.at[1] - 7 * unit}
                    textAnchor={labels[i].before ? "end" : "start"}
                    direction="ltr"
                    fontSize={12 * unit}
                    strokeWidth={3 * unit}
                  >
                    {labels[i].text}
                  </text>
                )}
              </g>
            </Tooltip.Floating>
          ))}
          {here && stand && (
            <Tooltip.Floating label={here.label}>
              <g className="view-here" role="img" aria-label={here.label}>
                <circle cx={stand[0]} cy={stand[1]} r={10 * unit} />
                <circle cx={stand[0]} cy={stand[1]} r={5 * unit} strokeWidth={2 * unit} />
              </g>
            </Tooltip.Floating>
          )}
        </svg>
      </div>
      {countries.length > 0 && (
        <p className="m-0 mt-2 text-xs text-muted">
          {countries
            .slice(0, 12)
            .map((c) => said.get(c.code))
            .join(" · ")}
          {countries.length > 12 && "…"}
        </p>
      )}
    </>
  );
}
