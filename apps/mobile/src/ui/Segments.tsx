/** One of a few, side by side, as the segmented control of the web app. */
import { Pressable, StyleSheet, View } from "react-native";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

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
  return (
    <View
      accessibilityRole="radiogroup"
      accessibilityLabel={label}
      style={[styles.all, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      {options.map((o) => {
        const on = o.value === value;
        return (
          <Pressable
            key={o.value}
            accessibilityRole="radio"
            accessibilityState={{ checked: on }}
            onPress={() => onChange(o.value)}
            style={[styles.one, on && { backgroundColor: theme.accent }]}
          >
            <Text style={[styles.text, { color: on ? theme.accentText : theme.text }]}>{o.label}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { flexDirection: "row", borderWidth: 1, borderRadius: 14, padding: 3, gap: 3 },
  one: {
    flex: 1,
    minHeight: 40,
    borderRadius: 11,
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: 8,
  },
  text: { fontSize: 14.5, fontWeight: "600", textAlign: "center" },
});
