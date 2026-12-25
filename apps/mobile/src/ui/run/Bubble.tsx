/** Messages, as in a messenger: what was asked with its tail on the person's side, what the sphere says on its own. */
import { type ReactNode, useState } from "react";
import { I18nManager, StyleSheet, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useLayout } from "@/layout";
import { mix, useTheme } from "../theme";
import { Text } from "@/ui/Text";

/** How far the tail goes out of the bubble. */
const OUT = 7;

function Tail({ color, side }: { color: string; side: "start" | "end" }) {
  const left = (side === "start") !== I18nManager.isRTL;
  return (
    <Svg
      width={20}
      height={18}
      viewBox="0 0 20 18"
      style={[
        styles.tail,
        side === "start" ? { start: -OUT } : { end: -OUT },
        left && { transform: [{ scaleX: -1 }] },
      ]}
    >
      {/* The same as .run-question::after on the web (globals.css). */}
      <Path d="M13 0c0 8 2 13.5 7 17.5-6 1-12.5 0-16.5-2.7L0 16.5V0Z" fill={color} />
    </Svg>
  );
}

export function Asked({ children }: { children: string | undefined }) {
  const theme = useTheme();
  return (
    <View style={[styles.bubble, styles.asked, { backgroundColor: theme.accent }]}>
      <Text style={[styles.question, { color: theme.accentText }]}>{children}</Text>
      <Tail color={theme.accent} side="end" />
    </View>
  );
}

/** Beside the small sphere, or in its place where there is none: two lines at most, and all of it once touched. `children`: what can be done about it. */
export function Said({ text, tone, children }: { text: string; tone: string; children?: ReactNode }) {
  const theme = useTheme();
  const { sphere } = useLayout();
  /** The words that are shown whole: others that follow are short again. */
  const [whole, setWhole] = useState<string>();
  const color = mix(tone, theme.surface, 0.08);
  return (
    <View style={[styles.bubble, styles.said, { backgroundColor: color }]}>
      <Text
        accessibilityLiveRegion="polite"
        numberOfLines={whole === text ? undefined : 2}
        onPress={() => setWhole(whole === text ? undefined : text)}
        suppressHighlighting
        style={[styles.words, { color: theme.text }]}
      >
        {text}
      </Text>
      {children}
      {sphere && <Tail color={color} side="start" />}
    </View>
  );
}

const styles = StyleSheet.create({
  bubble: { borderRadius: 20, paddingHorizontal: 14 },
  asked: { alignSelf: "flex-end", maxWidth: "85%", marginEnd: OUT, paddingVertical: 9 },
  question: { fontSize: 16, lineHeight: 22 },
  said: {
    alignSelf: "flex-start",
    maxWidth: "100%",
    minHeight: 40,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingVertical: 3,
  },
  words: { flexShrink: 1, fontSize: 14, lineHeight: 17 },
  tail: { position: "absolute", bottom: 0 },
});
