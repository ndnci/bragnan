/** One of a few, side by side, as the segmented control of the web app. */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

/** More choices than this do not share the width: each takes its room, and the line scrolls, as the tabs of the web do. */
const SHARED = 3;

export function Segments<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  /** What is chosen here, for a screen reader. */
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  const theme = useTheme();
  const scroll = useRef<ComponentRef<typeof ScrollView>>(null);
  const [places, setPlaces] = useState<Record<string, number>>({});
  const at = places[value];
  // The one that is chosen is on screen, with a part of the one before it.
  useEffect(() => {
    if (at !== undefined) scroll.current?.scrollTo({ x: Math.max(0, at - 48), animated: true });
  }, [at]);
  const wide = options.length > SHARED;
  const all = options.map((o) => {
    const on = o.value === value;
    return (
      <Pressable
        key={o.value}
        accessibilityRole="radio"
        accessibilityState={{ checked: on }}
        onPress={() => onChange(o.value)}
        onLayout={
          wide
            ? ({ nativeEvent }) => {
                const { x } = nativeEvent.layout;
                setPlaces((now) => (now[o.value] === x ? now : { ...now, [o.value]: x }));
              }
            : undefined
        }
        style={[styles.one, wide && styles.own, on && { backgroundColor: theme.accent }]}
      >
        <Text
          numberOfLines={wide ? 1 : undefined}
          style={[styles.text, { color: on ? theme.accentText : theme.text }]}
        >
          {o.label}
        </Text>
      </Pressable>
    );
  });
  return (
    <View
      accessibilityRole="radiogroup"
      accessibilityLabel={label}
      style={[styles.all, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      {wide ? (
        <ScrollView
          ref={scroll}
          horizontal
          showsHorizontalScrollIndicator={false}
          keyboardShouldPersistTaps="handled"
          style={styles.scroll}
          contentContainerStyle={styles.line}
        >
          {all}
        </ScrollView>
      ) : (
        all
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { flexDirection: "row", borderWidth: 1, borderRadius: 14, padding: 3, gap: 3 },
  scroll: { borderRadius: 11 },
  line: { flexGrow: 1, gap: 3 },
  one: {
    flex: 1,
    minHeight: 40,
    borderRadius: 11,
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: 8,
  },
  own: { flexGrow: 1, flexShrink: 0, flexBasis: "auto", paddingHorizontal: 14 },
  text: { fontSize: 14.5, fontWeight: "600", textAlign: "center" },
});
