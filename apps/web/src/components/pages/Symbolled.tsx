"use client";

import { Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { createElement, type ReactNode } from "react";
import { USUAL_SYMBOL, type TileConfig, type TileKind } from "@bragnan/client/pages";
import { SYMBOLS } from "@/lib/workspaces";
import { Tile as Choice } from "../panels/AvatarSettings";
import { TILE_ICONS } from "./meta";

const glyphOf = (kind: TileKind, symbol: string) => SYMBOLS[symbol] ?? TILE_ICONS[kind];

/** A figure, with the symbol that was chosen for it before it. */
export function Symbolled({
  kind,
  symbol,
  children,
}: {
  kind: TileKind;
  symbol?: string;
  children: ReactNode;
}) {
  if (!symbol) return children;
  return (
    <div className="page-clock-symbol">
      {createElement(glyphOf(kind, symbol), { stroke: 1.5, className: "text-accent", "aria-hidden": true })}
      {children}
    </div>
  );
}

/** Whether there is a symbol before the time, and which one. */
export function SymbolField({
  kind,
  config,
  onChange,
}: {
  kind: TileKind;
  config: TileConfig;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const ts = useTranslations("workspaces.symbols");
  const { symbol, ...rest } = config;
  return (
    <div className="flex flex-col gap-3">
      <Switch
        label={t("symbol")}
        description={t("symbolAbout")}
        checked={!!symbol}
        onChange={(e) => onChange(e.currentTarget.checked ? { ...rest, symbol: USUAL_SYMBOL } : rest)}
      />
      {symbol && (
        <div
          role="radiogroup"
          aria-label={t("symbolWhich")}
          className="grid grid-cols-[repeat(auto-fill,minmax(42px,1fr))] gap-1.5"
        >
          {[USUAL_SYMBOL, ...Object.keys(SYMBOLS)].map((s) => (
            <Choice
              key={s}
              choice={s}
              selected={symbol}
              onSelect={(now) => onChange({ ...rest, symbol: now })}
              label={s === USUAL_SYMBOL ? t("symbolUsual") : ts(s)}
            >
              <span className="grid size-8 place-items-center text-accent">
                {createElement(glyphOf(kind, s), { size: 21, stroke: 1.6, "aria-hidden": true })}
              </span>
            </Choice>
          ))}
        </div>
      )}
    </div>
  );
}
