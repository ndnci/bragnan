"use client";

import { useCallback, type RefCallback } from "react";

/**
 * For what scrolls without saying it: `data-above` and `data-below` say on which side it goes on,
 * so that it fades there. The element has the class `fades` (globals.css). A row that scrolls to the
 * side has `fades-across` and passes `across`: `data-before` and `data-after`, in the order it is read.
 */
export function useFades<T extends HTMLElement>(across = false): RefCallback<T> {
  return useCallback(
    (box: T | null) => {
      if (!box) return;
      const [start, end] = across ? ["data-before", "data-after"] : ["data-above", "data-below"];
      const look = () => {
        // From right to left, what is scrolled to the side is counted below zero
        const passed = across ? Math.abs(box.scrollLeft) : box.scrollTop;
        const left = across
          ? box.scrollWidth - box.clientWidth - passed
          : box.scrollHeight - box.clientHeight - passed;
        box.toggleAttribute(start, passed > 1);
        box.toggleAttribute(end, left > 1);
      };
      look();
      box.addEventListener("scroll", look, { passive: true });
      const sizes = new ResizeObserver(look);
      sizes.observe(box);
      // A full box keeps its size when something is added to it
      const content = new MutationObserver(look);
      content.observe(box, { childList: true });
      return () => {
        box.removeEventListener("scroll", look);
        sizes.disconnect();
        content.disconnect();
      };
    },
    [across],
  );
}
