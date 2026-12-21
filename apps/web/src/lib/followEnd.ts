"use client";

// An answer being written keeps its last words in view, until the person reads something else in it.

import { useCallback, useEffect, useRef, useState } from "react";
import { boxAround } from "./scrollMemory";

/** Closer than this to an end, it is reached. */
const NEAR = 24;
/** How long the end is still followed once all of it is written. */
const SETTLING = 600;

export interface Ends {
  /** There is more above. */
  above: boolean;
  /** There is more below. */
  below: boolean;
}

/** Whether there is more of a scrolling box on each side of what it shows. */
export function endsOf(box: { scrollTop: number; scrollHeight: number; clientHeight: number }): Ends {
  return {
    above: box.scrollTop > NEAR,
    below: box.scrollHeight - box.clientHeight - box.scrollTop > NEAR,
  };
}

/** A text selected in there. */
function selected(inside: HTMLElement): boolean {
  const selection = document.getSelection();
  return !!selection && !selection.isCollapsed && selection.containsNode(inside, true);
}

/**
 * For what shows a text that may still be `writing`: a ref for the element that holds it, whether there
 * is more on each side, and the way to each end. While it is written, the box that scrolls (this element,
 * or the page around it on a small screen) stays at the end of the text. It stops there when the person
 * scrolls away, points at it or selects some of it; coming back to the end goes on.
 */
export function useFollowEnd(writing: boolean) {
  const [body, setBody] = useState<HTMLElement | null>(null);
  const [ends, setEnds] = useState<Ends>({ above: false, below: false });
  const isWriting = useRef(false);
  useEffect(() => {
    if (writing) {
      isWriting.current = true;
      return;
    }
    // Its last form, and the steps that join it, still move the end.
    const over = setTimeout(() => (isWriting.current = false), SETTLING);
    return () => clearTimeout(over);
  }, [writing]);
  const box = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!body) return;
    const found = /auto|scroll/.test(getComputedStyle(body).overflowY) ? body : boxAround(body);
    box.current = found;
    if (!found) return;
    let following = true;
    let last = found.scrollTop;
    const look = () =>
      setEnds((was) => {
        const now = endsOf(found);
        return was.above === now.above && was.below === now.below ? was : now;
      });
    const onScroll = () => {
      // Only a person goes back up.
      if (found.scrollTop < last - 1) following = false;
      if (!endsOf(found).below) following = true;
      last = found.scrollTop;
      look();
    };
    const pointed = () => matchMedia("(hover: hover)").matches && body.matches(":hover");
    const onGrowth = () => {
      if (isWriting.current && following && !pointed() && !selected(body)) {
        found.scrollTop = found.scrollHeight;
        last = found.scrollTop;
      }
      look();
    };
    // The text grows inside; the room left for it changes too (the steps, the composer).
    const growth = new ResizeObserver(onGrowth);
    const watch = () => {
      growth.disconnect();
      growth.observe(found);
      for (const child of body.children) growth.observe(child);
    };
    const parts = new MutationObserver(watch);
    parts.observe(body, { childList: true });
    watch();
    found.addEventListener("scroll", onScroll, { passive: true });
    body.addEventListener("pointerleave", onGrowth);
    return () => {
      growth.disconnect();
      parts.disconnect();
      found.removeEventListener("scroll", onScroll);
      body.removeEventListener("pointerleave", onGrowth);
      box.current = null;
    };
  }, [body]);

  const goTo = useCallback((end: "top" | "bottom") => {
    const at = box.current;
    if (!at) return;
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    at.scrollTo({ top: end === "top" ? 0 : at.scrollHeight, behavior: calm ? "auto" : "smooth" });
  }, []);
  return { ref: setBody, ends, goTo };
}
