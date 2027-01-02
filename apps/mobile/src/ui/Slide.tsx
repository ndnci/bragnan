/** A slider with its name and what it is at, which follows what changes it from elsewhere. */
import { useState } from "react";
import Slider from "@react-native-community/slider";
import { StyleSheet, View } from "react-native";
import { mix, useTheme } from "./theme";
import { Text } from "./Text";

export function Slide({
  label,
  said,
  bare = false,
  tone,
  value,
  min,
  max,
  step,
  onChange,
  onDone,
}: {
  label: string;
  /** Where it is, as people read it. */
  said?: string;
  /** Without its name above it, where what is around says it. */
  bare?: boolean;
  /** Its colour, that of the app otherwise. */
  tone?: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange?: (value: number) => void;
  /** Once it is let go: for what is not to be done at each step. */
  onDone?: (value: number) => void;
}) {
  const theme = useTheme();
  const colour = tone ?? theme.accent;
  /** Where it was when a finger took it: the phone moves it by itself until it is let go. */
  const [held, setHeld] = useState<number | null>(null);
  return (
    <View>
      {!bare && (
        <View style={styles.between}>
          <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
          <Text style={[styles.label, { color: colour }]}>{said}</Text>
        </View>
      )}
      <Slider
        accessibilityLabel={label}
        accessibilityValue={said === undefined ? undefined : { text: said }}
        style={bare ? styles.bare : styles.slider}
        value={held ?? value}
        minimumValue={min}
        maximumValue={max}
        step={step}
        onSlidingStart={() => setHeld(value)}
        onSlidingComplete={(n) => {
          setHeld(null);
          onDone?.(n);
        }}
        onValueChange={onChange}
        minimumTrackTintColor={colour}
        maximumTrackTintColor={tone ? mix(tone, theme.surface, 0.4) : theme.line}
        thumbTintColor={colour}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  between: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 12 },
  label: { fontSize: 15, fontWeight: "500", flexShrink: 1 },
  slider: { width: "100%", height: 40 },
  bare: { width: "100%", height: 32 },
});
