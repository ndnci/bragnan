/**
 * What is touched where the sphere is drawn (Sky.tsx): a finger that moves turns it and lets it go
 * with its speed, a finger that does not starts talking.
 */
import { useMemo, useRef, type RefObject } from "react";
import { PanResponder, View, type HostInstance } from "react-native";
import * as Haptics from "expo-haptics";
import type { OrbSpin } from "@bragnan/presence/orbSpin";
import type { Box } from "@bragnan/presence/projection";
import { useStill } from "./still";

/** Further than this, the finger turns the sphere; nearer, it was a touch (points). */
const FAR = 6;

export function Orb({
  ref,
  box,
  spin,
  label,
  hint,
  busy,
  onTouch,
}: {
  ref?: RefObject<HostInstance | null>;
  box: Box;
  spin: RefObject<OrbSpin>;
  /** Who it is and what it is doing. */
  label: string;
  hint: string;
  busy: boolean;
  onTouch: () => void;
}) {
  const still = useStill();
  const now = useRef({ box, still, onTouch });
  now.current = { box, still, onTouch };
  const hand = useMemo(() => {
    let dragged = false;
    let at = { x: 0, y: 0 };
    return PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onMoveShouldSetPanResponder: () => true,
      onPanResponderGrant: () => {
        dragged = false;
        at = { x: 0, y: 0 };
      },
      onPanResponderMove: (e, g) => {
        const time = e.nativeEvent.timestamp;
        if (!dragged) {
          if (Math.hypot(g.dx, g.dy) < FAR) return;
          dragged = true;
          spin.current.grab(time);
        }
        spin.current.drag(g.dx - at.x, g.dy - at.y, now.current.box.width / 2, time);
        at = { x: g.dx, y: g.dy };
      },
      onPanResponderRelease: (e) => {
        if (dragged) return spin.current.release(e.nativeEvent.timestamp, now.current.still);
        void Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Soft).catch(() => undefined);
        now.current.onTouch();
      },
      onPanResponderTerminate: (e) => spin.current.release(e.nativeEvent.timestamp, true),
    });
  }, [spin]);
  return (
    <View
      ref={ref}
      collapsable={false}
      accessible
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={hint}
      accessibilityLiveRegion="polite"
      accessibilityState={{ busy }}
      onAccessibilityTap={onTouch}
      {...hand.panHandlers}
      style={{
        position: "absolute",
        left: box.left,
        top: box.top,
        width: box.width,
        height: box.height,
        borderRadius: box.width / 2,
      }}
    />
  );
}
