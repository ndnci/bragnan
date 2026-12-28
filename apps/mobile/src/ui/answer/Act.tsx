import { Pressable, StyleSheet } from "react-native";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

/** Something to press at the end of a title: a word, large enough for a finger. */
export function Act({ label, onPress }: { label: string; onPress: () => void }) {
  const theme = useTheme();
  return (
    <Pressable accessibilityRole="button" hitSlop={8} onPress={onPress} style={styles.act}>
      <Text style={[styles.word, { color: theme.accent }]}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  act: { minHeight: 32, justifyContent: "center" },
  word: { fontSize: 13, lineHeight: 18 },
});
