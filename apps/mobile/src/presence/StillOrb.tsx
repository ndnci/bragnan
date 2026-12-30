/** The sphere where the phone cannot draw the scene: its colour and its light still say its state. */
import { useEffect, useState } from "react";
import { Animated, Easing } from "react-native";
import Svg, { Circle, Defs, RadialGradient, Stop } from "react-native-svg";
import type { Box } from "@bragnan/presence/projection";
import { BEAT_SECONDS } from "@bragnan/presence/stage";
import { sphereTargets, stateColor, type PresenceState, type SphereTheme } from "@bragnan/presence/states";
import { tintedHex } from "@bragnan/presence/tint";
import { useTint } from "@/accent";
import { useStill } from "./still";

export function StillOrb({ state, theme, box }: { state: PresenceState; theme: SphereTheme; box: Box }) {
  const { state: color, dim, beats } = sphereTargets[state];
  const tint = useTint();
  const light = stateColor(theme, color, tint);
  const size = box.width * 1.6;
  const glow = useBeat(!!beats);
  return (
    <Animated.View
      style={{
        position: "absolute",
        left: box.left - box.width * 0.3,
        top: box.top - box.width * 0.3,
        opacity: glow,
      }}
    >
      <Svg width={size} height={size} viewBox="0 0 160 160" opacity={dim > 0 ? 0.5 : 1}>
        <Defs>
          <RadialGradient id="ball" cx="34%" cy="30%" r="78%">
            <Stop offset="0" stopColor="#ffffff" stopOpacity={0.75} />
            <Stop offset="0.35" stopColor={light} stopOpacity={0.85} />
            <Stop offset="1" stopColor={light} stopOpacity={0.3} />
          </RadialGradient>
          <RadialGradient id="halo" cx="50%" cy="50%" r="50%">
            <Stop offset="0.55" stopColor={light} stopOpacity={0.35} />
            <Stop offset="1" stopColor={light} stopOpacity={0} />
          </RadialGradient>
        </Defs>
        <Circle cx={80} cy={80} r={80} fill="url(#halo)" />
        {/* The sphere is of the night on both screens. */}
        <Circle cx={80} cy={80} r={50} fill={tintedHex("#1a1638", tint)} />
        <Circle cx={80} cy={80} r={50} fill="url(#ball)" />
      </Svg>
    </Animated.View>
  );
}

/** Its light beats while it waits for the person, unless they want less movement. */
function useBeat(on: boolean): Animated.Value {
  const still = useStill();
  const [light] = useState(() => new Animated.Value(1));
  useEffect(() => {
    if (!on || still) return light.setValue(1);
    const to = (toValue: number) =>
      Animated.timing(light, {
        toValue,
        duration: BEAT_SECONDS * 500,
        easing: Easing.inOut(Easing.quad),
        useNativeDriver: true,
      });
    const beat = Animated.loop(Animated.sequence([to(0.5), to(1)]));
    beat.start();
    return () => beat.stop();
  }, [light, on, still]);
  return light;
}
