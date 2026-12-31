"use client";

import { useRef, useState, type PointerEvent, type ReactNode, type RefObject } from "react";

/** Less than this is a press, not a rectangle. */
const LEAST = 5;

/**
 * A rectangle drawn with the mouse from an empty place of the list chooses what it touches, as on the desk of a computer. `drawn` says
 * whether the press that just ended was one.
 */
export function useRubberBand(
  list: RefObject<HTMLElement | null>,
  onChoose: (keys: string[], add: boolean) => void,
) {
  const [box, setBox] = useState<{ left: number; top: number; width: number; height: number } | null>(null);
  const was = useRef(false);

  const start = (e: PointerEvent) => {
    const room = list.current;
    was.current = false;
    if (!room || e.target !== room || e.button !== 0 || e.pointerType !== "mouse") return;
    const add = e.ctrlKey || e.metaKey;
    const from = { x: e.clientX, y: e.clientY };
    const move = (now: globalThis.PointerEvent) => {
      if (!was.current && Math.hypot(now.clientX - from.x, now.clientY - from.y) < LEAST) return;
      was.current = true;
      const edge = room.getBoundingClientRect();
      const x = [from.x, now.clientX].sort((a, b) => a - b) as [number, number];
      const y = [from.y, now.clientY].sort((a, b) => a - b) as [number, number];
      setBox({ left: x[0] - edge.left, top: y[0] - edge.top, width: x[1] - x[0], height: y[1] - y[0] });
      const keys = [...room.querySelectorAll<HTMLElement>(":scope > [role=option]")].flatMap((cell) => {
        const c = cell.getBoundingClientRect();
        const touched = c.left < x[1] && c.right > x[0] && c.top < y[1] && c.bottom > y[0];
        return touched && cell.dataset.key ? [cell.dataset.key] : [];
      });
      onChoose(keys, add);
    };
    const end = () => {
      setBox(null);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };

  const drawing: ReactNode = box && (
    <div
      aria-hidden="true"
      className="pointer-events-none absolute z-10 rounded-sm border border-accent bg-[var(--accent)]/15"
      style={box}
    />
  );
  return { start, box: drawing, drawn: () => was.current };
}
