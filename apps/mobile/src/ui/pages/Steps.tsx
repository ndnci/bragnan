/** Where one is in what is done one thing at a time, as on the web: what was done is a press away, what comes waits. */
import { Pressable, StyleSheet, View } from "react-native";
import { useTheme } from "../theme";
import { Text } from "../Text";

export function Steps({
  label,
  steps,
  at,
  onStep,
}: {
  label: string;
  steps: readonly string[];
  at: number;
  onStep: (to: number) => void;
}) {
  const theme = useTheme();
  return (
    <View accessibilityLabel={label} style={styles.steps}>
      {steps.map((name, i) => {
        const reached = i <= at;
        return (
          <Pressable
            key={name}
            style={styles.step}
            disabled={i >= at}
            accessibilityRole="button"
            accessibilityLabel={`${i + 1}. ${name}`}
            accessibilityState={{ selected: i === at, disabled: i > at }}
            onPress={() => onStep(i)}
          >
            <View style={[styles.line, { backgroundColor: reached ? theme.accent : theme.line }]} />
            <Text
              numberOfLines={2}
              style={[
                styles.name,
                { color: i === at ? theme.text : theme.muted },
                i === at && { fontWeight: "600" },
              ]}
            >
              {`${i + 1}. ${name}`}
            </Text>
          </Pressable>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  steps: { flexDirection: "row", gap: 8 },
  step: { flex: 1, minHeight: 44, gap: 6 },
  line: { height: 4, borderRadius: 2 },
  name: { fontSize: 13, lineHeight: 17 },
});
