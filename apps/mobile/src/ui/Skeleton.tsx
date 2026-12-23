/** The shape of what is on its way: the screen is there at once, and nothing jumps when it comes. */
import { useEffect, useState, type ReactNode } from "react";
import { Animated, Easing, StyleSheet, View, type DimensionValue } from "react-native";
import { useStill } from "@/presence/still";
import { useTheme } from "./theme";

export function Bone({
  width = "100%",
  height = 14,
  round = 7,
}: {
  width?: DimensionValue;
  height?: number;
  round?: number;
}) {
  const theme = useTheme();
  return <View style={{ width, height, borderRadius: round, backgroundColor: theme.line }} />;
}

/** Breathes slowly, unless the person wants less movement. A screen reader is told that it loads. */
export function Waiting({ children }: { children: ReactNode }) {
  const still = useStill();
  const [light] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (still) return light.setValue(1);
    const to = (toValue: number) =>
      Animated.timing(light, {
        toValue,
        duration: 750,
        easing: Easing.inOut(Easing.quad),
        useNativeDriver: true,
      });
    const breath = Animated.loop(Animated.sequence([to(0.45), to(1)]));
    breath.start();
    return () => breath.stop();
  }, [light, still]);
  return (
    <Animated.View
      accessible
      accessibilityRole="progressbar"
      accessibilityState={{ busy: true }}
      style={[styles.whole, { opacity: light }]}
    >
      {children}
    </Animated.View>
  );
}

const WIDTHS: readonly DimensionValue[] = ["62%", "78%", "48%", "70%", "55%"];

/** Lines of a list: a title and what is under it. */
export function SkeletonRows({ count = 5 }: { count?: number }) {
  const theme = useTheme();
  return (
    <Waiting>
      {Array.from({ length: count }, (_, i) => (
        <View key={i} style={[styles.row, { borderColor: theme.line }]}>
          <Bone width={WIDTHS[i % WIDTHS.length]!} height={15} />
          <Bone width={WIDTHS[(i + 2) % WIDTHS.length]!} height={11} />
        </View>
      ))}
    </Waiting>
  );
}

/** Paragraphs. */
export function SkeletonText({ lines = 8 }: { lines?: number }) {
  return (
    <Waiting>
      <View style={styles.text}>
        {Array.from({ length: lines }, (_, i) => (
          <Bone key={i} width={i === lines - 1 ? "40%" : i % 3 === 1 ? "92%" : "100%"} />
        ))}
      </View>
    </Waiting>
  );
}

const styles = StyleSheet.create({
  whole: { alignSelf: "stretch" },
  row: {
    minHeight: 60,
    justifyContent: "center",
    gap: 9,
    paddingVertical: 12,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  text: { gap: 12, paddingVertical: 8 },
});
