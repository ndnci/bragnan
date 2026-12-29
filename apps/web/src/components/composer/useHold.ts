"use client";

import { useCallback, useEffect, useRef, type PointerEvent } from "react";
import type { Voice } from "./useVoice";

/** Held this long once it listens: letting go ends it. Any other press is a click, and listening goes on. */
export const HELD_MS = 450;

/**
 * The two ways to speak with one button: a click listens until the next click, however long the
 * silences; a press listens for as long as it is held. The button gives its place to the waves as
 * soon as it listens, so the end of the press is heard on the window.
 *
 * What counts is how long the finger stayed once the microphone was open: nobody spoke before. A phone takes a
 * second to open it, and more when it asks whether it may: a finger lifted meanwhile ended a listening that had
 * not begun, and nothing was recorded.
 */
export function useHold({ start, finish, phase }: Pick<Voice, "start" | "finish" | "phase">) {
  const latest = useRef(finish);
  /** Since when it listens. */
  const open = useRef<number | null>(null);
  useEffect(() => {
    latest.current = finish;
  });
  useEffect(() => {
    open.current = phase === "listening" ? performance.now() : null;
  }, [phase]);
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
          const forget = () => letGo.current?.();
          const up = () => {
            forget();
            if (open.current !== null && performance.now() - open.current >= HELD_MS) latest.current();
          };
          forget();
          window.addEventListener("pointerup", up);
          // The device took the finger over, to ask for the microphone for instance: nobody let go.
          window.addEventListener("pointercancel", forget);
          letGo.current = () => {
            window.removeEventListener("pointerup", up);
            window.removeEventListener("pointercancel", forget);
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
