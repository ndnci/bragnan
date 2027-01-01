"use client";

import { Skeleton } from "@mantine/core";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { createElement, useEffect } from "react";
import { shapeOf, shapeOfPage, type PageShape, type Waiting } from "@bragnan/client/pageShape";
import { isOwn, mayChange, pageKeys, type Page } from "@/lib/pages";
import { BARE, iconOf, PageMark, useTileName, useTone } from "./meta";
import { heightOf, narrow, placed, useArea } from "./place";
import { ShownBy } from "./SharePage";

/** Where the widgets of a page were, kept on this device: kinds and places, none of its words. */
const shapeKey = (id: string) => `bragnan.page.shape.${id}`;

function keptShape(id: string): PageShape | null {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(shapeKey(id)) ?? "null");
    return Array.isArray(kept) ? shapeOfPage(kept) : null;
  } catch {
    return null;
  }
}

/** The change of the assistant that the person chose to keep, on this device (History.tsx): nothing is said of it again. */
function keptChange(id: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(`bragnan.page-kept.${id}`) ?? "null");
  } catch {
    return null;
  }
}

/** Keeps where the widgets of a page are, for the next time it is opened on this device. */
export function useKeptShape(page: Page) {
  const shape = JSON.stringify(shapeOfPage(page.tiles));
  useEffect(() => {
    try {
      localStorage.setItem(shapeKey(page.id), shape);
    } catch {
      /* storage unavailable: the page is drawn once it is read */
    }
  }, [page.id, shape]);
}

/**
 * What a widget will show, while it is read: the same outline as what takes its place, so that nothing moves when it comes.
 * `quiet` inside a page that is itself waiting: it is said once, by the page.
 */
export function TileSkeleton({ kind, round, quiet }: { kind: string; round?: boolean; quiet?: boolean }) {
  const tc = useTranslations();
  const shape = shapeOf(kind, round);
  return (
    <div
      className="tile-waiting"
      data-shape={shape}
      data-testid="tile-waiting"
      {...(quiet
        ? { "aria-hidden": true }
        : { role: "status", "aria-busy": true, "aria-label": tc("common.loading") })}
    >
      {DRAWN[shape]}
    </div>
  );
}

const line = (width: string, height = 10) => <Skeleton height={height} width={width} radius="xl" />;

const DRAWN: Record<Waiting, React.ReactNode> = {
  rows: (
    <>
      {[62, 48, 70, 40, 56, 44].map((width, i) => (
        <div key={i} className="flex items-center gap-3">
          <Skeleton height={18} width={18} radius={6} className="shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            {line(`${width}%`)}
            {line(`${width - 22}%`, 8)}
          </div>
        </div>
      ))}
    </>
  ),
  figure: (
    <>
      <Skeleton height="34cqh" width="62%" radius={14} />
      {line("38%")}
    </>
  ),
  weather: (
    <>
      <div className="flex items-center gap-3">
        <Skeleton height={44} width={44} circle className="shrink-0" />
        <div className="flex flex-1 flex-col gap-2">
          <Skeleton height={26} width={70} radius={8} />
          {line("46%", 8)}
        </div>
      </div>
      <div className="mt-2 grid grid-cols-6 gap-2">
        {Array.from({ length: 6 }, (_, i) => (
          <div key={i} className="flex flex-col items-center gap-1.5">
            {line("70%", 8)}
            <Skeleton height={18} width={18} circle />
            {line("80%", 8)}
          </div>
        ))}
      </div>
    </>
  ),
  bars: (
    <>
      {line("46%", 12)}
      <div className="flex min-h-0 flex-1 flex-col justify-around gap-2">
        {[78, 92, 44, 61, 30].map((width, i) => (
          <div key={i} className="flex items-center gap-3">
            <Skeleton height={8} width="16%" radius="xl" className="shrink-0" />
            <Skeleton height={22} width={`${width * 0.8}%`} radius={4} />
          </div>
        ))}
      </div>
    </>
  ),
  ring: (
    <>
      {line("46%", 12)}
      <div className="flex min-h-0 flex-1 items-center gap-[8%]">
        <Skeleton height="min(78cqh, 42cqw)" width="min(78cqh, 42cqw)" circle className="shrink-0" />
        <div className="flex min-w-0 flex-1 flex-col gap-3">
          {[70, 82, 64, 76].map((width, i) => (
            <Skeleton key={i} height={10} width={`${width}%`} radius="xl" />
          ))}
        </div>
      </div>
    </>
  ),
  grid: (
    <div className="grid min-h-0 flex-1 grid-cols-7 content-start gap-x-2 gap-y-3">
      {Array.from({ length: 35 }, (_, i) => (
        <Skeleton key={i} height={18} radius={6} />
      ))}
    </div>
  ),
  table: (
    <>
      {[0, 1, 2, 3, 4, 5].map((row) => (
        <div key={row} className="grid grid-cols-[1.6fr_1fr_1fr_0.8fr] gap-3">
          {[78, 60, 70, 50].map((width, i) => (
            <Skeleton key={i} height={row === 0 ? 8 : 12} width={`${width}%`} radius="xl" />
          ))}
        </div>
      ))}
    </>
  ),
  text: (
    <>
      {[92, 84, 96, 58, 88, 72, 40].map((width, i) => (
        <Skeleton key={i} height={10} width={`${width}%`} radius="xl" />
      ))}
    </>
  ),
  ask: (
    <>
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3">
        <Skeleton height={26} width={26} radius={8} />
        {line("min(240px, 60%)")}
      </div>
      <Skeleton height={112} radius={22} />
    </>
  ),
  block: <Skeleton height="100%" radius={12} className="min-h-0 flex-1" />,
};

/**
 * A page while it is read: its widgets where they are, each with the outline of what it shows. From what is already known of it
 * (the list of the pages), or from where they were the last time on this device; else a few of them, as a new page has.
 */
export function PageSkeleton({ id }: { id: string }) {
  const tc = useTranslations();
  const known = useQueryClient()
    .getQueryData<Page[]>(pageKeys.list)
    ?.find((p) => p.id === id);
  const shape = known ? shapeOfPage(known.tiles) : (keptShape(id) ?? FIRST);
  const { area, width, wide, unit } = useArea();
  const tone = useTone();
  const name = useTileName();
  // As many buttons as the page will have: sharing is its owner's, the others are for who may change it.
  const buttons = !known
    ? [110]
    : isOwn(known)
      ? [100, 116, 150, 114]
      : mayChange(known)
        ? [116, 150, 114]
        : [];
  return (
    <div
      className="mx-auto flex w-full max-w-[1500px] flex-col gap-4"
      role="status"
      aria-busy="true"
      aria-label={tc("common.loading")}
      data-testid="page-waiting"
      style={tone(known?.colour ?? null)}
    >
      <div className="page-over flex items-center gap-2" aria-hidden="true">
        <Skeleton height={40} width={40} radius={13} />
        {known ? <PageMark page={known} size={40} /> : <Skeleton height={40} width={40} radius={13} />}
        {known ? (
          <div className="min-w-0 flex-1">
            <div className="truncate text-[22px] font-medium tracking-[-0.4px] max-sm:text-lg">
              {known.name}
            </div>
            <ShownBy page={known} />
          </div>
        ) : (
          <span className="flex-1">
            <Skeleton height={18} width={180} radius="xl" />
          </span>
        )}
        {buttons.map((wide, i) => (
          <Skeleton key={i} height={36} width={wide} radius={10} className="max-sm:hidden" />
        ))}
        {/* On a phone, sharing is in the settings, and a button is its drawing alone. */}
        {buttons.slice(known && isOwn(known) ? 1 : 0).map((_, i) => (
          <Skeleton key={i} height={40} width={40} radius={10} className="sm:hidden" />
        ))}
      </div>
      {/* What the assistant changed is said above the widgets: its room is kept, so that they do not go down when it comes. */}
      {known?.undo && mayChange(known) && keptChange(id) !== known.undo && (
        <Skeleton height={60} radius={12} aria-hidden="true" />
      )}
      <div
        ref={area}
        className="page-tiles"
        data-wide={wide || undefined}
        aria-hidden="true"
        style={wide ? { height: heightOf(shape) } : undefined}
      >
        {width > 0 &&
          shape.map((tile) => {
            const whole = known?.tiles.find((t) => t.id === tile.id);
            // A page nothing is known of has boxes, not widgets of a kind.
            const bare = !tile.kind || (!whole?.title && BARE.includes(tile.kind));
            return (
              <div
                key={tile.id}
                className="page-tile"
                data-kind={tile.kind}
                style={{ ...(wide ? placed(tile, unit) : narrow(tile)), ...tone(whole?.colour ?? null) }}
              >
                {bare ? (
                  <div className="h-2.5 flex-none" />
                ) : (
                  <div className="page-tile-head">
                    {createElement(iconOf(tile.kind), {
                      size: 16,
                      stroke: 1.7,
                      className: "shrink-0 text-accent",
                    })}
                    {whole ? (
                      <span className="min-w-0 flex-1 truncate text-[13.5px] font-medium">{name(whole)}</span>
                    ) : (
                      <Skeleton height={10} width="38%" radius="xl" />
                    )}
                  </div>
                )}
                <div className="page-tile-body">
                  <TileSkeleton kind={tile.kind} round={tile.round} quiet />
                </div>
              </div>
            );
          })}
      </div>
    </div>
  );
}

/** A page nothing is known of yet, on this device: boxes of no kind, so that nothing is promised. */
const FIRST: PageShape = [
  { id: "a", kind: "", x: 0, y: 0, w: 8, h: 6 },
  { id: "b", kind: "", x: 8, y: 0, w: 4, h: 6 },
  { id: "c", kind: "", x: 0, y: 6, w: 12, h: 4 },
];
