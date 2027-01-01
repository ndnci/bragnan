import { useCallback, useState } from "react";
import { COLUMNS, type Place } from "@bragnan/client/grid";

/** The height of a row, and what is left between two widgets. */
export const ROW = 56;
export const GAP = 12;
/** Narrower than this, the widgets are one under the other, in the order they are read. */
const WIDE = 760;
/** The kinds that fill the height they are given: the others take what they need, up to it. */
const FILLS: Record<string, number> = {
  app: Infinity,
  clock: 2,
  countdown: 3,
  timer: 3,
  terminal: 7,
  site: 9,
  html: Infinity,
};

/** The height of a widget where they are one under the other: an empty calendar does not take a whole screen.
 * The one that asks Bragnan sees to its own. */
export const narrow = ({ kind, h }: Pick<Place, "h"> & { kind: string }): React.CSSProperties =>
  kind === "ask"
    ? {}
    : kind in FILLS
      ? { height: Math.min(h, FILLS[kind]!) * ROW }
      : { maxHeight: h * ROW - GAP };

/** Where a widget is on a wide screen, `unit` being the width of a column. */
export const placed = ({ x, y, w, h }: Omit<Place, "id">, unit: number): React.CSSProperties => ({
  insetInlineStart: x * unit,
  top: y * ROW,
  width: w * unit - GAP,
  height: h * ROW - GAP,
});

/** The height of all of them on a wide screen. */
export const heightOf = (tiles: readonly Place[]) => Math.max(0, ...tiles.map((t) => t.y + t.h)) * ROW - GAP;

/** How wide the page is: `area` goes on what holds the widgets. */
export function useArea() {
  const [width, setWidth] = useState(0);
  const area = useCallback((el: HTMLDivElement | null) => {
    if (!el) return;
    const observer = new ResizeObserver(() => setWidth(el.clientWidth));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return { area, width, wide: width >= WIDE, unit: (width + GAP) / COLUMNS };
}
