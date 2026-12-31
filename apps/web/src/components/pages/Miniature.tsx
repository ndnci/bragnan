"use client";

import { IconPlus } from "@tabler/icons-react";
import { COLUMNS, type Place } from "@bragnan/client/grid";
import { configOf, firstWords } from "@bragnan/client/pages";
import type { ComponentProps } from "react";
import type { PageTile } from "@/lib/pages";
import { Behind } from "./Behind";
import { iconOf, useTileName, useTone } from "./meta";

/** Rows in the picture: a longer page is cut, a shorter one leaves room under it. */
const ROWS = 12;

type Drawn = Place & Pick<PageTile, "kind"> & Partial<Pick<PageTile, "title" | "colour" | "config">>;

/** A page in small: its tiles where they are, with their mark and their first words. What it shows is said beside it. */
export function Miniature({
  tiles,
  behind,
}: {
  tiles: readonly Drawn[];
  /** The picture it has behind it. */
  behind?: ComponentProps<typeof Behind> | null;
}) {
  const tone = useTone();
  const name = useTileName();
  return (
    <div aria-hidden="true" className="page-miniature">
      {behind && <Behind {...behind} />}
      {tiles.length === 0 && !behind && (
        <div className="page-miniature-empty">
          <IconPlus stroke={1.8} />
        </div>
      )}
      <div className="page-miniature-tiles">
        {tiles
          .filter((t) => t.y < ROWS)
          .map((tile) => {
            const Icon = iconOf(tile.kind);
            const { text } = configOf(tile.config);
            return (
              <div
                key={tile.id}
                className="page-miniature-tile"
                style={{
                  insetInlineStart: `${(tile.x / COLUMNS) * 100}%`,
                  top: `${(tile.y / ROWS) * 100}%`,
                  width: `${(tile.w / COLUMNS) * 100}%`,
                  height: `${(tile.h / ROWS) * 100}%`,
                  ...tone(tile.colour),
                }}
              >
                <div>
                  <span className="page-miniature-name">
                    <Icon size={10} stroke={1.8} />
                    <span>{name({ kind: tile.kind, title: tile.title, config: tile.config ?? {} })}</span>
                  </span>
                  {text ? (
                    <span className="page-miniature-words">{firstWords(text, 160)}</span>
                  ) : (
                    <span className="page-miniature-lines" />
                  )}
                </div>
              </div>
            );
          })}
      </div>
    </div>
  );
}
