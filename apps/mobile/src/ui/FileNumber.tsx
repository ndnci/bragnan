/**
 * The number of a file among those of a message, from two files on: people write “file 2”, and the assistant is told
 * the same numbers (crates/agent/src/attachments.rs).
 */
import { StyleSheet, View, type StyleProp, type ViewStyle } from "react-native";
import { Text } from "@/ui/Text";
import { useTheme } from "./theme";

export function FileNumber({ n, label, style }: { n: number; label: string; style?: StyleProp<ViewStyle> }) {
  const theme = useTheme();
  return (
    <View
      accessible
      accessibilityLabel={label}
      // What is under it is pressed through it.
      pointerEvents="none"
      style={[styles.badge, { backgroundColor: theme.surface, borderColor: theme.line }, style]}
    >
      <Text style={[styles.number, { color: theme.text }]}>{n}</Text>
    </View>
  );
}

const styles = StyleSheet.create({
  badge: {
    minWidth: 20,
    height: 20,
    paddingHorizontal: 5,
    borderRadius: 10,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: "center",
    justifyContent: "center",
  },
  number: { fontSize: 12, lineHeight: 16, fontWeight: "600" },
});
