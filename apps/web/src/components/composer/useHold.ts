"use client";

import { useCallback, useEffect, useRef, type PointerEvent } from "react";
import type { Voice } from "./useVoice";

/** A press this long is held: letting go ends it. A shorter one is a click, and listening goes on. */
export const HELD_MS = 450;

/**
 * The two ways to speak with one button: a click listens until the next click, however long the
 * silences; a press listens for as long as it is held. The button gives its place to the waves as
 * soon as it listens, so the end of the press is heard on the window.
 */
export function useHold({ start, finish }: Pick<Voice, "start" | "finish">) {
  const latest = useRef(finish);
  useEffect(() => {
    latest.current = finish;
  });
  const letGo = useRef<(() => void) | null>(null);
  useEffect(() => () => letGo.current?.(), []);

  return useCallback(
    (began: () => void) => {
      const go = () => {
        began();
        start({ pauses: false });
      };
      return {
        onPointerDown: (e: PointerEvent) => {
          if (e.button !== 0) return;
          const at = performance.now();
          const up = () => {
            letGo.current?.();
            if (performance.now() - at >= HELD_MS) latest.current();
          };
          letGo.current?.();
          window.addEventListener("pointerup", up);
          window.addEventListener("pointercancel", up);
          letGo.current = () => {
            window.removeEventListener("pointerup", up);
            window.removeEventListener("pointercancel", up);
            letGo.current = null;
          };
          go();
        },
        // The keyboard and screen readers, which press nothing; twice is once.
        onClick: go,
        // A long press on a touch screen is not a request for a menu.
        onContextMenu: (e: { preventDefault: () => void }) => e.preventDefault(),
      };
    },
    [start],
  );
}
