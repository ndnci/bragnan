/** Going from page to page with a finger, for the web and the phone. */

export interface Point {
  x: number;
  y: number;
}
/** How far a finger goes to mean the next page and not a tap, in pixels. */
const FAR = 60;

/** Where a finger that went from one point to another asks to go: clearly to a side, not down a text. */
export function swiped(from: Point, to: Point, rtl: boolean): "previous" | "next" | null {
  const [x, y] = [to.x - from.x, to.y - from.y];
  if (Math.abs(x) < FAR || Math.abs(x) < Math.abs(y) * 2) return null;
  // The page follows the finger: towards where a line starts is the next one.
  return x < 0 !== rtl ? "next" : "previous";
}
