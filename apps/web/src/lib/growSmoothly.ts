import { useLayoutEffect, useRef, type RefObject } from "react";

/** How long the sphere takes to change size (milliseconds). */
export const GROW_MS = 360;

/**
 * Changes of the element's size and place play as a movement of the compositor (FLIP: the new
 * layout at once, drawn from the old one and eased back to its place) rather than as a width
 * changing frame by frame. A width transition laid out the whole page and drew it again at every
 * frame: the sphere grew in jolts. Places are read from the layout (`offset*`), which a transform in
 * progress does not change.
 */
export function useGrowSmoothly(ref: RefObject<HTMLElement | null>) {
  const last = useRef<{ x: number; y: number; w: number } | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const now = { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth };
    const before = last.current;
    last.current = now;
    if (!before || now.w === 0 || Math.abs(before.w - now.w) < 1) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const dx = before.x + before.w / 2 - (now.x + now.w / 2);
    const dy = before.y + before.w / 2 - (now.y + now.w / 2);
    el.style.transition = "none";
    el.style.transform = `translate(${dx}px, ${dy}px) scale(${before.w / now.w})`;
    // Read back so the browser starts from there, then let it ease to the new place.
    void el.offsetWidth;
    el.style.transition = `transform ${GROW_MS}ms cubic-bezier(0.2, 0.8, 0.2, 1)`;
    el.style.transform = "";
    const done = () => {
      el.style.transition = "";
    };
    el.addEventListener("transitionend", done, { once: true });
    return () => el.removeEventListener("transitionend", done);
  });
}
