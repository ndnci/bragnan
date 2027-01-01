"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import {
  IconCheck,
  IconChevronDown,
  IconChevronUp,
  IconLayoutGrid,
  IconPencil,
  IconPlus,
  IconSettings,
  IconSparkles,
  IconX,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type KeyboardEvent, type PointerEvent } from "react";
import { inOrder, moved, reordered, resized, samePlaces, stepped, type Way } from "@bragnan/client/grid";
import { leastOf, MOST_TILES } from "@bragnan/client/pages";
import { useCan } from "@/lib/access";
import { errorMessage } from "@/lib/errors";
import {
  isOwn,
  mayChange,
  useArrange,
  usePage,
  useRemovePicture,
  useRemoveTile,
  type Page,
  type PageTile,
} from "@/lib/pages";
import { useUi } from "@/lib/store";
import { useThing } from "@/lib/thing";
import { useSure } from "@/lib/useSure";
import { Alert } from "../Alert";
import { DisabledReason, Explained } from "../Explain";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";
import { Behind, behindUrl } from "./Behind";
import { PageData } from "./data";
import { AgentDid } from "./History";
import { AskToChange } from "./AskForPage";
import { PageMark, useTileName, useTone } from "./meta";
import { PageSettings, type PageTab } from "./PageSettings";
import { GAP, heightOf, narrow, placed, ROW, useArea } from "./place";
import { ShareButton, ShownBy } from "./SharePage";
import { TileBody, TileHead } from "./Tile";
import { TileWindow } from "./TileWindow";
import { PageSkeleton, useKeptShape } from "./Waiting";

/** One page: its tiles, and the ways to arrange them. */
export function PageScreen({ id }: { id: string }) {
  const t = useTranslations("pages");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const page = usePage(id);
  if (page.isError && !page.data)
    return (
      <div className="mx-auto flex max-w-[640px] flex-col items-start gap-3">
        <Alert color="red">{errorMessage(page.error, tc)}</Alert>
        <Button variant="default" onClick={() => go({ panel: null, pages: true })}>
          {t("all")}
        </Button>
      </div>
    );
  if (!page.data) return <PageSkeleton id={id} />;
  return (
    <PageData page={page.data}>
      <Opened page={page.data} />
    </PageData>
  );
}

function Opened({ page }: { page: Page }) {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const go = useUi((s) => s.go);
  const tone = useTone();
  const changes = mayChange(page);
  const [asked, setArranging] = useState(false);
  // Whoever shared it can take the right to change it back while it is being arranged.
  const arranging = asked && changes;
  const asks = useCan("ask");
  const [asking, setAsking] = useState(false);
  const [settings, setSettings] = useState<PageTab | "any" | null>(null);
  /** The window of a tile: a new one, or the one that is changed. */
  const [tile, setTile] = useState<PageTile | "new" | null>(null);
  const full = page.tiles.length >= MOST_TILES;
  const src = behindUrl(page);
  useKeptShape(page);
  return (
    <div
      // A right-click beside its widgets offers what its bar does, under its name (ADR-0275).
      data-place={page.name}
      className="mx-auto flex w-full max-w-[1500px] flex-col gap-4"
      style={tone(page.colour)}
      data-behind={src ? true : undefined}
    >
      {src && page.picture && <Behind src={src} looks={page.picture} />}
      <div className="page-over flex flex-wrap items-center gap-2">
        <Tooltip label={t("all")}>
          <ActionIcon
            variant="default"
            size={40}
            radius={13}
            aria-label={t("all")}
            onClick={() => go({ panel: null, pages: true })}
          >
            <IconLayoutGrid size={20} stroke={1.6} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
        <span className={arranging ? "max-sm:hidden" : undefined}>
          <PageMark page={page} size={40} />
        </span>
        {/* On a phone, the name has the whole line and the buttons the next one. */}
        <div
          className={`min-w-0 flex-1 ${changes ? (arranging ? "max-sm:basis-[calc(100%-48px)]" : "max-sm:basis-[calc(100%-96px)]") : ""}`}
        >
          <h1 className="m-0 truncate text-[22px] font-medium tracking-[-0.4px] max-sm:text-lg" dir="auto">
            {page.name}
          </h1>
          <ShownBy page={page} />
        </div>
        <div data-place-acts="screen" className="contents">
          {/* On a phone, sharing is in the settings. */}
          {isOwn(page) && !arranging && (
            <span className="max-sm:hidden">
              <ShareButton page={page} />
            </span>
          )}
          {changes && asks && !arranging && (
            <Explained info={tips("rework")}>
              <Button
                variant="default"
                className="page-bar-button max-sm:flex-1"
                leftSection={<IconSparkles size={16} aria-hidden="true" />}
                onClick={() => setAsking(true)}
              >
                <span className="page-bar-word">{t("rework.open")}</span>
              </Button>
            </Explained>
          )}
          {changes && (
            <Explained info={tips("settings")}>
              <Button
                variant="default"
                className="page-bar-button max-sm:flex-1"
                leftSection={<IconSettings size={16} aria-hidden="true" />}
                onClick={() => setSettings("any")}
              >
                <span className="page-bar-word">{t("settings.open")}</span>
              </Button>
            </Explained>
          )}
          {changes && (
            <DisabledReason
              reason={full ? t("fullPage", { max: MOST_TILES }) : null}
              info={tips("add")}
              className="max-sm:flex-1"
            >
              <Button
                variant={arranging ? "light" : "default"}
                disabled={full}
                className="page-bar-button max-sm:w-full"
                leftSection={<IconPlus size={16} aria-hidden="true" />}
                onClick={() => setTile("new")}
              >
                <span className="page-bar-word">{t("tile.add")}</span>
              </Button>
            </DisabledReason>
          )}
          {changes &&
            page.tiles.length > 0 &&
            (arranging ? (
              <Button
                className="max-sm:flex-1"
                leftSection={<IconCheck size={16} aria-hidden="true" />}
                onClick={() => setArranging(false)}
              >
                {t("done")}
              </Button>
            ) : (
              <Explained info={tips("arrange")}>
                <Button
                  variant="default"
                  className="page-bar-button max-sm:flex-1"
                  leftSection={<IconPencil size={16} aria-hidden="true" />}
                  onClick={() => setArranging(true)}
                >
                  <span className="page-bar-word">{t("arrange")}</span>
                </Button>
              </Explained>
            ))}
        </div>
      </div>
      {changes && <AgentDid page={page} onAll={() => setSettings("history")} />}
      {page.picture?.gone && changes && <Gone page={page} onAnother={() => setSettings("looks")} />}
      {page.tiles.length === 0 ? (
        <div className="page-over grid place-items-center gap-3 rounded-2xl border border-dashed border-line px-6 py-16 text-center">
          <p className="m-0 max-w-md text-sm text-muted">{changes ? t("empty") : t("emptySeen")}</p>
        </div>
      ) : (
        <Tiles
          page={page}
          arranging={arranging}
          onEdit={setTile}
          onArrange={changes ? () => setArranging(true) : undefined}
        />
      )}
      {asking && <AskToChange page={page} onClose={() => setAsking(false)} />}
      {settings && (
        <PageSettings
          page={page}
          tab={settings === "any" ? undefined : settings}
          onClose={() => setSettings(null)}
        />
      )}
      {tile && (
        <TileWindow page={page} tile={tile === "new" ? undefined : tile} onClose={() => setTile(null)} />
      )}
    </div>
  );
}

/** The file of the picture was deleted: why the page looks otherwise, and what can be done. */
function Gone({ page, onAnother }: { page: Page; onAnother: () => void }) {
  const t = useTranslations("pages.behind");
  const notify = useNotify();
  const take = useRemovePicture();
  return (
    <Notice tone="warn">
      {t("gone")}
      <span className="mt-2 flex flex-wrap gap-2">
        <Button size="compact-sm" variant="light" onClick={onAnother}>
          {t("another")}
        </Button>
        <Button
          size="compact-sm"
          variant="subtle"
          color="gray"
          loading={take.isPending}
          onClick={() => take.mutate(page.id, { onError: notify.error })}
        >
          {t("off")}
        </Button>
      </span>
    </Notice>
  );
}

/** What the pointer holds: a tile that moves, or its corner. */
interface Held {
  id: string;
  corner: boolean;
  /** Where the pointer took it, in the page, and how far it went. */
  from: [number, number];
  by: [number, number];
}

const WAYS: Record<string, Way> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
};

function Tiles({
  page,
  arranging,
  onEdit,
  onArrange,
}: {
  page: Page;
  arranging: boolean;
  onEdit: (tile: PageTile) => void;
  /** Absent for who may not change the page. */
  onArrange?: () => void;
}) {
  const t = useTranslations("pages");
  const notify = useNotify();
  const arrange = useArrange(page.id);
  const { area, width, wide, unit } = useArea();
  const [held, setHeld] = useState<Held | null>(null);
  // Said to who does not see the tiles move.
  const [told, setTold] = useState("");
  const name = useTileName();
  const rtl = typeof document !== "undefined" && document.documentElement.dir === "rtl";
  /** The tiles as they would be if the pointer let go now. */
  const pulled = ({ id, corner, by }: Held): PageTile[] => {
    const tile = page.tiles.find((x) => x.id === id);
    if (!tile) return page.tiles;
    const [dx, dy] = [((rtl ? -1 : 1) * by[0]) / unit, by[1] / ROW];
    return corner
      ? resized(page.tiles, id, tile.w + dx, tile.h + dy, leastOf(tile.kind))
      : moved(page.tiles, id, tile.x + dx, tile.y + dy);
  };
  const shown = held ? pulled(held) : page.tiles;
  const put = (tiles: PageTile[]) => {
    if (!samePlaces(tiles, page.tiles)) arrange.mutate(tiles, { onError: notify.error });
  };

  const take = (id: string, corner: boolean) => (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setHeld({ id, corner, from: [e.pageX, e.pageY], by: [0, 0] });
  };
  const pull = (e: PointerEvent<HTMLElement>) => {
    if (!held) return;
    // Near the top or the bottom, the page follows.
    const edge = e.clientY < 90 ? -14 : e.clientY > window.innerHeight - 60 ? 14 : 0;
    if (edge) window.scrollBy(0, edge);
    setHeld({ ...held, by: [e.pageX - held.from[0], e.pageY - held.from[1]] });
  };
  const drop = () => {
    if (held) put(pulled(held));
    setHeld(null);
  };
  const pointer = { onPointerMove: pull, onPointerUp: drop, onPointerCancel: () => setHeld(null) };

  const keys = (tile: PageTile) => (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape" && held) return setHeld(null);
    const side = WAYS[e.key];
    if (!side || e.target !== e.currentTarget) return;
    e.preventDefault();
    const way = rtl && side === "left" ? "right" : rtl && side === "right" ? "left" : side;
    const now = e.shiftKey
      ? resized(
          page.tiles,
          tile.id,
          tile.w + (way === "right" ? 1 : way === "left" ? -1 : 0),
          tile.h + (way === "down" ? 1 : way === "up" ? -1 : 0),
          leastOf(tile.kind),
        )
      : stepped(page.tiles, tile.id, way);
    const at = now.find((x) => x.id === tile.id)!;
    put(now);
    setTold(t("tile.at", { name: name(tile), column: at.x + 1, row: at.y + 1, width: at.w, height: at.h }));
  };

  const order = inOrder(shown);
  return (
    <>
      <div
        ref={area}
        className="page-tiles"
        data-wide={wide || undefined}
        data-arranging={arranging || undefined}
        style={wide ? { height: heightOf(shown) } : undefined}
      >
        {width > 0 &&
          order.map((tile, i) => {
            const taken = held?.id === tile.id ? held : null;
            const was = taken && page.tiles.find((x) => x.id === tile.id)!;
            // The one that is held is under the pointer; the others are already where they will be.
            const at = was ?? tile;
            return (
              <TileFrame
                key={tile.id}
                page={page}
                tile={tile}
                arranging={arranging}
                held={!!taken}
                style={
                  wide
                    ? {
                        insetInlineStart: at.x * unit,
                        top: at.y * ROW,
                        width: Math.max(
                          2 * unit,
                          at.w * unit - GAP + (taken?.corner ? (rtl ? -1 : 1) * taken.by[0] : 0),
                        ),
                        height: Math.max(ROW, at.h * ROW - GAP + (taken?.corner ? taken.by[1] : 0)),
                        transform:
                          taken && !taken.corner
                            ? `translate(${taken.by[0]}px, ${taken.by[1]}px)`
                            : undefined,
                      }
                    : narrow(tile)
                }
                move={wide && arranging ? { onPointerDown: take(tile.id, false), ...pointer } : undefined}
                size={wide && arranging ? { onPointerDown: take(tile.id, true), ...pointer } : undefined}
                onKeyDown={wide && arranging ? keys(tile) : undefined}
                onStep={
                  wide
                    ? undefined
                    : {
                        up: i > 0 ? () => put(reordered(page.tiles, tile.id, -1)) : null,
                        down: i < order.length - 1 ? () => put(reordered(page.tiles, tile.id, 1)) : null,
                      }
                }
                onEdit={() => onEdit(tile)}
                onArrange={onArrange}
              />
            );
          })}
        {wide && held && <Landing tile={shown.find((x) => x.id === held.id)} unit={unit} />}
      </div>
      <p className="sr-only" role="status">
        {told}
      </p>
      {arranging && wide && <p className="page-over m-0 text-center text-xs text-muted">{t("tile.keys")}</p>}
    </>
  );
}

/** Where the tile goes if it is let go now. */
function Landing({ tile, unit }: { tile: PageTile | undefined; unit: number }) {
  if (!tile) return null;
  return <div aria-hidden="true" className="page-landing" style={placed(tile, unit)} />;
}

type Handlers = Pick<
  React.DOMAttributes<HTMLElement>,
  "onPointerDown" | "onPointerMove" | "onPointerUp" | "onPointerCancel"
>;

function TileFrame({
  page,
  tile,
  arranging,
  held,
  style,
  move,
  size,
  onKeyDown,
  onStep,
  onEdit,
  onArrange,
}: {
  page: Page;
  tile: PageTile;
  arranging: boolean;
  held: boolean;
  style: React.CSSProperties;
  move?: Handlers;
  size?: Handlers;
  onKeyDown?: (e: KeyboardEvent<HTMLElement>) => void;
  /** On a narrow screen: before or after its neighbour; nothing at the ends. */
  onStep?: { up: (() => void) | null; down: (() => void) | null };
  onEdit: () => void;
  onArrange?: () => void;
}) {
  const t = useTranslations("pages.tile");
  const tp = useTranslations("pages");
  const name = useTileName()(tile);
  const tone = useTone();
  const sure = useSure();
  const remove = useRemoveTile(page.id);
  const notify = useNotify();
  const take = () => void sure("pageTile", { name }, () => remove.mutate(tile.id, { onError: notify.error }));
  // What a right-click on it offers (ADR-0275): what its buttons do while the page is arranged. Then, they are there themselves.
  const thing = useThing(() =>
    onArrange && !arranging
      ? [
          { id: "edit", label: t("change"), sign: <IconSettings size={16} stroke={1.7} />, run: onEdit },
          {
            id: "arrange",
            label: tp("arrange"),
            sign: <IconPencil size={16} stroke={1.7} />,
            run: onArrange,
          },
          { id: "remove", label: t("take"), sign: <IconX size={16} stroke={1.7} />, danger: true, run: take },
        ]
      : [],
  );
  return (
    <section
      ref={thing}
      data-thing={name}
      aria-label={name}
      className="page-tile"
      data-testid="page-tile"
      data-kind={tile.kind}
      data-held={held || undefined}
      tabIndex={onKeyDown ? 0 : undefined}
      onKeyDown={onKeyDown}
      style={{ ...style, ...tone(tile.colour) }}
    >
      <TileHead tile={tile} name={name} arranging={arranging} handlers={move}>
        {arranging && (
          <span className="flex shrink-0 items-center gap-0.5">
            {onStep && (
              <>
                <TileButton label={t("up", { name })} onClick={onStep.up}>
                  <IconChevronUp size={16} aria-hidden="true" />
                </TileButton>
                <TileButton label={t("down", { name })} onClick={onStep.down}>
                  <IconChevronDown size={16} aria-hidden="true" />
                </TileButton>
              </>
            )}
            <TileButton label={t("edit", { name })} does={t("change")} onClick={onEdit}>
              <IconPencil size={15} aria-hidden="true" />
            </TileButton>
            <TileButton label={t("remove", { name })} does={t("take")} danger onClick={take}>
              <IconX size={16} aria-hidden="true" />
            </TileButton>
          </span>
        )}
      </TileHead>
      {/* While the page is arranged, a tile is moved, never used. */}
      <div className="page-tile-body" inert={arranging}>
        <TileBody page={page} tile={tile} />
      </div>
      {size && <span aria-hidden="true" className="page-tile-corner" {...size} />}
    </section>
  );
}

function TileButton({
  label,
  does,
  danger,
  onClick,
  children,
}: {
  label: string;
  /** Its short name, in the menu of a right-click: the widget is named at its top. */
  does?: string;
  /** It takes something away. */
  danger?: boolean;
  onClick: (() => void) | null;
  children: React.ReactNode;
}) {
  return (
    <Tooltip label={label} disabled={!onClick}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size={28}
        aria-label={label}
        data-does={does}
        data-danger={danger || undefined}
        disabled={!onClick}
        data-reason-shown
        onClick={onClick ?? undefined}
      >
        {children}
      </ActionIcon>
    </Tooltip>
  );
}
