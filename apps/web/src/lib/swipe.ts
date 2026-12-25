import { useRef, type TouchEvent } from "react";

interface Point {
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

/** Whether something under the finger goes sideways by itself: a wide table, the steps, a field. */
function movesItself(target: EventTarget, page: Element): boolean {
  for (let el = target instanceof Element ? target : null; el && el !== page; el = el.parentElement)
    if (el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX !== "visible") return true;
  return false;
}

/** Goes to the page before or after with one finger. The arrows do the same, for who has no finger on it. */
export function useSwipe(on: boolean, go: (way: "previous" | "next") => void) {
  const start = useRef<Point | null>(null);
  if (!on) return {};
  return {
    onTouchStart: (e: TouchEvent) => {
      const touch = e.touches[0];
      const alone = e.touches.length === 1 && touch;
      start.current =
        alone && !movesItself(e.target, e.currentTarget) ? { x: touch.clientX, y: touch.clientY } : null;
    },
    onTouchEnd: (e: TouchEvent) => {
      const touch = e.changedTouches[0];
      const from = start.current;
      start.current = null;
      if (!from || !touch || !window.getSelection()?.isCollapsed) return;
      const way = swiped(
        from,
        { x: touch.clientX, y: touch.clientY },
        document.documentElement.dir === "rtl",
      );
      if (way) go(way);
    },
  };
}
