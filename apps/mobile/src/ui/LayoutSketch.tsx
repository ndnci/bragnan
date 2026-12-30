/** What an arrangement of the home screen looks like, drawn from its zones (contracts/layouts.json), as on the web. */
import { StyleSheet, View } from "react-native";
import Svg, { Circle, Rect } from "react-native-svg";
import { PHONE_FRAME, type Layout, type Zone } from "@bragnan/client/layouts";
import { mix, useTheme } from "./theme";

export function LayoutSketch({
  layout,
  width,
  accent,
}: {
  layout: Layout;
  width: number;
  /** The colour of its own, when it has one. */
  accent?: string;
}) {
  const theme = useTheme();
  const height = (width * PHONE_FRAME.height) / PHONE_FRAME.width;
  return (
    <View
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={[
        styles.frame,
        { width, height, borderRadius: width / 9, borderColor: theme.line, backgroundColor: theme.bg },
      ]}
    >
      <Svg width="100%" height="100%" viewBox={`0 0 ${PHONE_FRAME.width} ${PHONE_FRAME.height}`}>
        {layout.zones.map((zone, i) => (
          <Drawn key={i} {...zone} accent={accent ?? theme.accent} />
        ))}
      </Svg>
    </View>
  );
}

function Drawn({ kind, at, accent }: Zone & { accent: string }) {
  const theme = useTheme();
  const [x = 0, y = 0, width = 0, height = 0] = at;
  if (kind === "sphere")
    return <Circle cx={x + width / 2} cy={y + height / 2} r={Math.min(width, height) / 2} fill={accent} />;
  const fill =
    kind === "question"
      ? mix(accent, theme.bg, 0.55)
      : kind === "answer" || kind === "box"
        ? mix(theme.muted, theme.bg, 0.16)
        : mix(theme.muted, theme.bg, 0.35);
  const lines = kind === "answer" ? Math.max(1, Math.floor((height - 1.5) / 2)) : 0;
  return (
    <>
      <Rect x={x} y={y} width={width} height={height} rx={Math.min(1.8, height / 2)} fill={fill} />
      {/* The last line of a text is shorter. */}
      {Array.from({ length: lines }, (_, i) => (
        <Rect
          key={i}
          x={x + 2}
          y={y + 1.8 + i * 2}
          width={(width - 4) * (i === lines - 1 ? 0.6 : 1)}
          height={0.9}
          rx={0.4}
          fill={mix(theme.muted, theme.bg, 0.5)}
        />
      ))}
    </>
  );
}

const styles = StyleSheet.create({ frame: { overflow: "hidden", borderWidth: 1 } });
