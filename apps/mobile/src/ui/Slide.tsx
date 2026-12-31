/** A slider with its name and what it is at, which follows what changes it from elsewhere. */
import { useState } from "react";
import Slider from "@react-native-community/slider";
import { StyleSheet, View } from "react-native";
import { useTheme } from "./theme";
import { Text } from "./Text";

export function Slide({
  label,
  said,
  value,
  min,
  max,
  step,
  onChange,
}: {
  label: string;
  /** Where it is, as people read it. */
  said: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
}) {
  const theme = useTheme();
  /** Where it was when a finger took it: the phone moves it by itself until it is let go. */
  const [held, setHeld] = useState<number | null>(null);
  return (
    <View>
      <View style={styles.between}>
        <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
        <Text style={[styles.label, { color: theme.accent }]}>{said}</Text>
      </View>
      <Slider
        accessibilityLabel={label}
        accessibilityValue={{ text: said }}
        style={styles.slider}
        value={held ?? value}
        minimumValue={min}
        maximumValue={max}
        step={step}
        onSlidingStart={() => setHeld(value)}
        onSlidingComplete={() => setHeld(null)}
        onValueChange={onChange}
        minimumTrackTintColor={theme.accent}
        maximumTrackTintColor={theme.line}
        thumbTintColor={theme.accent}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  between: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 12 },
  label: { fontSize: 15, fontWeight: "500", flexShrink: 1 },
  slider: { width: "100%", height: 40 },
});
