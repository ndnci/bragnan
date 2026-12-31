"use client";

import { useCallback, useEffect, useRef } from "react";
import { moreActs, type Act } from "./rightClick";

/**
 * What the menu of a right-click offers on a thing besides its own buttons: what is otherwise on the screen it opens, such as the
 * status of a task. The ref goes on the row or the card. The same functions as there, with the same questions before.
 */
export function useThing(acts: () => Act[]): (el: Element | null) => void {
  const latest = useRef(acts);
  useEffect(() => {
    latest.current = acts;
  });
  return useCallback((el: Element | null) => {
    if (el) moreActs.set(el, () => latest.current());
  }, []);
}
