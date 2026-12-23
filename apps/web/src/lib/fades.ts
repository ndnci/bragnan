"use client";

import { useCallback, type RefCallback } from "react";

/**
 * For what scrolls without saying it: `data-above` and `data-below` say on which side it goes on,
 * so that it fades there. The element has the class `fades` (globals.css).
 */
export function useFades<T extends HTMLElement>(): RefCallback<T> {
  return useCallback((box: T | null) => {
    if (!box) return;
    const look = () => {
      box.toggleAttribute("data-above", box.scrollTop > 1);
      box.toggleAttribute("data-below", box.scrollTop + box.clientHeight < box.scrollHeight - 1);
    };
    look();
    box.addEventListener("scroll", look, { passive: true });
    const sizes = new ResizeObserver(look);
    sizes.observe(box);
    return () => {
      box.removeEventListener("scroll", look);
      sizes.disconnect();
    };
  }, []);
}
