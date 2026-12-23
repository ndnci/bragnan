/** The sphere where the phone cannot draw the scene: its colour and its light still say its state. */
import Svg, { Circle, Defs, RadialGradient, Stop } from "react-native-svg";
import type { Box } from "@bragnan/presence/projection";
import { sphereTargets, stateColors, type PresenceState, type SphereTheme } from "@bragnan/presence/states";

export function StillOrb({ state, theme, box }: { state: PresenceState; theme: SphereTheme; box: Box }) {
  const { state: color, dim } = sphereTargets[state];
  const light = stateColors[theme][color];
  const size = box.width * 1.6;
  return (
    <Svg
      width={size}
      height={size}
      viewBox="0 0 160 160"
      style={{ position: "absolute", left: box.left - box.width * 0.3, top: box.top - box.width * 0.3 }}
      opacity={dim > 0 ? 0.5 : 1}
    >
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
      <Circle cx={80} cy={80} r={50} fill="#1a1638" />
      <Circle cx={80} cy={80} r={50} fill="url(#ball)" />
    </Svg>
  );
}
