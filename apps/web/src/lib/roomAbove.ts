"use client";

import { useCallback, type RefCallback } from "react";

/** Between the buttons of the header and what stands under them. */
const GAP = 12;
/** Never less: a title, a line to scroll and the buttons to answer. */
const LEAST = 220;

/**
 * For a card that grows upwards from the bottom of the box it is placed in: `--room` is the height it may
 * take before it goes under the buttons of the header, or out of the screen. Its own content scrolls then.
 * For one that stands around the middle of that box, `--above` is how far it may go over that middle.
 */
export function useRoomAbove<T extends HTMLElement>(on: boolean): RefCallback<T> {
  return useCallback(
    (card: T | null) => {
      const place = card?.offsetParent;
      if (!on || !card || !place) return;
      const measure = () => {
        const bar = document.querySelector("header")?.getBoundingClientRect().bottom ?? 0;
        // Of the box, not of the card: it moves while it appears.
        const box = place.getBoundingClientRect();
        const room = box.bottom - bar - GAP;
        card.style.setProperty("--room", `${Math.round(Math.max(LEAST, room))}px`);
        const above = box.top + box.height / 2 - bar - GAP;
        card.style.setProperty("--above", `${Math.round(Math.max(LEAST / 4, above))}px`);
      };
      measure();
      // What is around the box moves it without changing its size.
      const sizes = new ResizeObserver(measure);
      sizes.observe(document.documentElement);
      for (const near of place.parentElement?.children ?? []) sizes.observe(near);
      window.addEventListener("resize", measure);
      return () => {
        sizes.disconnect();
        window.removeEventListener("resize", measure);
      };
    },
    [on],
  );
}
