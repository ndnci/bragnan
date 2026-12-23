/** What is behind the sphere on a light screen: the morning of the web app (`--sky`, apps/web/src/app/globals.css). */
import { StyleSheet } from "react-native";
import Svg, { Defs, LinearGradient, RadialGradient, Rect, Stop } from "react-native-svg";

/** Its last colour, that of the bar below it. */
export const MORNING_FOOT = "#ffece6";

/** Lights laid over it: their colour, where they are and how far they reach, in shares of the screen. */
const LIGHTS = [
  { id: "glow", color: "#fffafd", cx: "50%", cy: "24%", rx: "90%", ry: "42%", to: 0.7 },
  { id: "blue", color: "#cad3ff", cx: "0%", cy: "0%", rx: "80%", ry: "45%", to: 0.8 },
  { id: "lilac", color: "#e2cbfc", cx: "100%", cy: "8%", rx: "80%", ry: "55%", to: 0.8 },
] as const;

export function Morning() {
  // Drawn in shares of itself: on Android, "100%" keeps the first height the screen had.
  return (
    <Svg style={StyleSheet.absoluteFill} viewBox="0 0 100 100" preserveAspectRatio="none">
      <Defs>
        <LinearGradient id="day" x1="0" y1="0" x2="0" y2="1">
          <Stop offset="0" stopColor="#dfdffc" />
          <Stop offset="0.45" stopColor="#ece4fa" />
          <Stop offset="1" stopColor={MORNING_FOOT} />
        </LinearGradient>
        {LIGHTS.map(({ id, color, to, ...place }) => (
          <RadialGradient key={id} id={id} {...place}>
            <Stop offset="0" stopColor={color} stopOpacity={1} />
            {/* It goes out slowly: a straight fall shows where it ends. */}
            <Stop offset={to * 0.35} stopColor={color} stopOpacity={0.55} />
            <Stop offset={to * 0.65} stopColor={color} stopOpacity={0.18} />
            <Stop offset={to} stopColor={color} stopOpacity={0} />
          </RadialGradient>
        ))}
      </Defs>
      <Rect width={100} height={100} fill="url(#day)" />
      {["lilac", "blue", "glow"].map((id) => (
        <Rect key={id} width={100} height={100} fill={`url(#${id})`} />
      ))}
    </Svg>
  );
}
