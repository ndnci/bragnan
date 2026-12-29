"use client";

// What an answer waits for (a decision, or a choice to go on) is often under many lines: whether some of it is out of
// sight, and the way there.

import { useCallback, useEffect, useState } from "react";

/** What waits for the person in an answer: a decision (`data-decide`), or how it goes on (`data-choose`). */
const AWAITED = "[data-decide], [data-choose]";
/** How long it is shown where the person was taken. */
const FOUND = 1_600;

/**
 * For the element that holds an answer: how many things wait for the person in it while none of them is in sight,
 * else 0, and the way to the first one.
 */
export function useAwaited() {
  const [body, setBody] = useState<HTMLElement | null>(null);
  const [hidden, setHidden] = useState(0);

  useEffect(() => {
    if (!body) return;
    const seen = new Map<Element, boolean>();
    const tell = () => setHidden([...seen.values()].some(Boolean) ? 0 : seen.size);
    const sight = new IntersectionObserver((entries) => {
      for (const e of entries) if (seen.has(e.target)) seen.set(e.target, e.isIntersecting);
      tell();
    });
    const look = () => {
      const now = new Set(body.querySelectorAll(AWAITED));
      let changed = false;
      for (const el of seen.keys())
        if (!now.has(el)) {
          sight.unobserve(el);
          seen.delete(el);
          changed = true;
        }
      for (const el of now)
        if (!seen.has(el)) {
          // In sight until it is known not to be: nothing is said for a moment.
          seen.set(el, true);
          sight.observe(el);
        }
      if (changed) tell();
    };
    const parts = new MutationObserver(look);
    parts.observe(body, { childList: true, subtree: true });
    look();
    return () => {
      parts.disconnect();
      sight.disconnect();
      setHidden(0);
    };
  }, [body]);

  const goThere = useCallback(() => {
    const to = body?.querySelector<HTMLElement>(AWAITED);
    if (!to) return;
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    to.scrollIntoView({ block: "center", behavior: calm ? "auto" : "smooth" });
    // With the keyboard, what comes next is what waits.
    if (!to.hasAttribute("tabindex")) to.tabIndex = -1;
    to.focus({ preventScroll: true });
    to.setAttribute("data-found", "");
    setTimeout(() => to.removeAttribute("data-found"), FOUND);
  }, [body]);

  return { ref: setBody, hidden, goThere };
}
