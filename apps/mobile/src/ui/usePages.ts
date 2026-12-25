/** Goes to the page before or after with one finger (@bragnan/client/swipe). What scrolls sideways keeps its own move. */
import { useMemo, useRef } from "react";
import { I18nManager, PanResponder } from "react-native";
import { swiped } from "@bragnan/client/swipe";

/** From here on, a finger that goes to a side is not a touch any more (points). */
const SIDEWAYS = 24;

export function usePages(on: boolean, go: (way: "previous" | "next") => void) {
  const now = useRef({ on, go });
  now.current = { on, go };
  return useMemo(
    () =>
      PanResponder.create({
        onMoveShouldSetPanResponder: (_e, { dx, dy, numberActiveTouches }) =>
          now.current.on &&
          numberActiveTouches === 1 &&
          Math.abs(dx) > SIDEWAYS &&
          Math.abs(dx) > Math.abs(dy) * 2,
        onPanResponderRelease: (_e, { dx, dy }) => {
          const way = swiped({ x: 0, y: 0 }, { x: dx, y: dy }, I18nManager.isRTL);
          if (way) now.current.go(way);
        },
      }).panHandlers,
    [],
  );
}
