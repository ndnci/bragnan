/** How far something is, of a whole of 1. */
import { StyleSheet, View } from "react-native";
import { useTheme } from "./theme";

export function Bar({ part, label, tone }: { part: number; label: string; tone?: string }) {
  const theme = useTheme();
  const now = Math.round(part * 100);
  return (
    <View
      accessible
      accessibilityRole="progressbar"
      accessibilityLabel={label}
      accessibilityValue={{ min: 0, max: 100, now }}
      style={[styles.bar, { backgroundColor: theme.line }]}
    >
      <View style={[styles.full, { width: `${now}%`, backgroundColor: tone ?? theme.accent }]} />
    </View>
  );
}

const styles = StyleSheet.create({
  bar: { height: 8, borderRadius: 4, overflow: "hidden" },
  full: { height: 8, borderRadius: 4 },
});
