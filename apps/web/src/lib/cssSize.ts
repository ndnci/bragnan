"use client";

import { useCallback } from "react";

/**
 * Gives the size of an element to the styles of the page, in a variable of its root: what is laid out beside
 * it follows it, whatever it holds. The callback is the element's `ref`.
 */
export function useCssSize(name: `--${string}`, side: "offsetWidth" | "offsetHeight") {
  return useCallback(
    (el: HTMLElement | null) => {
      if (!el) return;
      const root = document.documentElement;
      const observer = new ResizeObserver(() => root.style.setProperty(name, `${el[side]}px`));
      observer.observe(el);
      return () => {
        observer.disconnect();
        root.style.removeProperty(name);
      };
    },
    [name, side],
  );
}
