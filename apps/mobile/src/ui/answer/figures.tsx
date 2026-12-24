import { StyleSheet, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useTranslations } from "use-intl";
import { valueOf } from "@bragnan/client/formula";
import { sparkline } from "@bragnan/client/plot";
import type { FactsView, ProgressItem, ProgressView, Stat, StatsView } from "@bragnan/client/views";
import { useTheme } from "../theme";
import { useAnswer, useWrite } from "./context";
import { Frame, Line, Small, toneInk, useWidth } from "./parts";
import { Text } from "@/ui/Text";

/** Key figures, side by side. */
export function Stats({ title, items }: StatsView) {
  return (
    <Frame title={title} bare>
      <View style={styles.tiles}>
        {items.map((item, i) => (
          <Figure key={i} item={item} />
        ))}
      </View>
    </Frame>
  );
}

function Figure({ item }: { item: Stat }) {
  const t = useTranslations("views");
  const theme = useTheme();
  const { scope } = useAnswer();
  const write = useWrite();
  const [width, measure] = useWidth();
  const value = valueOf(item.value, scope);
  const change = item.change === undefined ? null : valueOf(item.change, scope);
  const up = (change ?? 0) >= 0;
  const good = !item.better || !change ? null : up === (item.better === "up");
  const changed = change === null ? "" : write(Math.abs(change), { unit: item.change_unit ?? item.unit });
  return (
    <View style={[styles.tile, { borderColor: theme.line }]}>
      <Line style={[styles.label, { color: theme.muted }]}>{item.label}</Line>
      {/* What cannot be computed is a dash; words given as a value stay words. */}
      <Text style={[styles.figure, { color: theme.text }]}>
        {value !== null ? write(value, item) : /^\s*=/.test(String(item.value)) ? "–" : item.value}
      </Text>
      {change !== null && (
        <Text
          accessibilityLabel={`${t(up ? "up" : "down")} ${changed}`}
          style={[styles.change, { color: good === null ? theme.muted : good ? theme.ok : theme.danger }]}
        >
          {up ? "↗" : "↘"} {changed}
        </Text>
      )}
      {item.trend && item.trend.length > 1 && (
        <View onLayout={measure} style={styles.trend}>
          {width > 0 && (
            <Svg width={width} height={34}>
              <Path
                d={sparkline(item.trend, width, 34)}
                fill="none"
                stroke={theme.chart[0]}
                strokeWidth={2}
              />
            </Svg>
          )}
        </View>
      )}
      {item.note && <Line style={[styles.label, { color: theme.muted }]}>{item.note}</Line>}
    </View>
  );
}

/** How far something is: bars, rings or gauges. */
export function ProgressOf({ title, style = "bars", items }: ProgressView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const { scope } = useAnswer();
  const write = useWrite();
  const read = (item: ProgressItem) => {
    const value = valueOf(item.value, scope);
    const max = item.max === undefined ? 100 : valueOf(item.max, scope);
    const part = value === null || !max ? 0 : Math.min(1, Math.max(0, value / max));
    const of = item.max !== undefined && max !== null && item.unit !== "%";
    const said = value === null ? "–" : write(value, item);
    return {
      part,
      color: toneInk(theme, item.tone),
      said: of ? t("of", { value: said, max: write(max, item) }) : said,
    };
  };
  if (style === "bars")
    return (
      <Frame title={title}>
        {items.map((item, i) => {
          const { part, color, said } = read(item);
          return (
            <View key={i} style={styles.progress}>
              <View style={styles.between}>
                <Line style={styles.grow}>{item.label}</Line>
                <Small>{said}</Small>
              </View>
              <Bar part={part} color={color} />
            </View>
          );
        })}
      </Frame>
    );
  return (
    <Frame title={title}>
      <View style={styles.rings}>
        {items.map((item, i) => {
          const { part, color, said } = read(item);
          return (
            <View key={i} style={styles.ring}>
              <Ring part={part} color={color} said={said} half={style === "gauge"} />
              <Line style={styles.center}>{item.label}</Line>
            </View>
          );
        })}
      </View>
    </Frame>
  );
}

export function Bar({ part, color }: { part: number; color: string }) {
  const theme = useTheme();
  return (
    <View style={[styles.bar, { backgroundColor: theme.line }]}>
      <View style={[styles.filled, { backgroundColor: color, width: `${part * 100}%` }]} />
    </View>
  );
}

/** A circle, or half of one, drawn as far as it goes. */
function Ring({ part, color, said, half }: { part: number; color: string; said: string; half: boolean }) {
  const theme = useTheme();
  const [size, thick] = half ? [132, 12] : [104, 10];
  const r = (size - thick) / 2;
  const c = size / 2;
  const track = half
    ? `M${thick / 2} ${c}A${r} ${r} 0 0 1 ${size - thick / 2} ${c}`
    : `M${c} ${thick / 2}A${r} ${r} 0 1 1 ${c - 0.01} ${thick / 2}`;
  const length = (half ? Math.PI : 2 * Math.PI) * r;
  const line = { d: track, fill: "none", strokeWidth: thick, strokeLinecap: "round" as const };
  return (
    <View>
      <Svg width={size} height={half ? c + thick / 2 : size}>
        <Path {...line} stroke={theme.line} />
        {part > 0 && <Path {...line} stroke={color} strokeDasharray={[length * part, length * 2]} />}
      </Svg>
      <View style={[StyleSheet.absoluteFill, half ? styles.low : styles.middle]}>
        <Text style={[styles.said, { color: theme.text, maxWidth: size - thick * 3 }]}>{said}</Text>
      </View>
    </View>
  );
}

/** What is known of one thing, a line each. */
export const Facts = ({ title, items }: FactsView) => (
  <Frame title={title}>
    <FactList items={items} />
  </Frame>
);

export function FactList({ items }: { items: FactsView["items"] }) {
  const theme = useTheme();
  return (
    <View style={styles.facts}>
      {items.map((item, i) => (
        <View key={i} style={styles.between}>
          <Line style={[styles.term, { color: theme.muted }]}>{item.label}</Line>
          <Line style={styles.fact}>{item.value}</Line>
        </View>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  tiles: { flexDirection: "row", flexWrap: "wrap", gap: 10 },
  tile: {
    flexGrow: 1,
    flexBasis: "44%",
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 12,
    padding: 12,
    gap: 2,
  },
  label: { fontSize: 13, lineHeight: 18 },
  figure: { fontSize: 22, fontWeight: "600" },
  change: { fontSize: 13, fontWeight: "600" },
  trend: { marginTop: 4 },
  progress: { gap: 5 },
  between: { flexDirection: "row", justifyContent: "space-between", gap: 12 },
  grow: { flex: 1 },
  bar: { height: 8, borderRadius: 4, overflow: "hidden" },
  filled: { height: 8, borderRadius: 4 },
  rings: { flexDirection: "row", flexWrap: "wrap", justifyContent: "center", gap: 18 },
  ring: { alignItems: "center", gap: 6, maxWidth: 150 },
  middle: { alignItems: "center", justifyContent: "center" },
  low: { alignItems: "center", justifyContent: "flex-end" },
  said: { fontSize: 13, fontWeight: "600", textAlign: "center" },
  center: { textAlign: "center" },
  facts: { gap: 7 },
  term: { flex: 2 },
  fact: { flex: 3 },
});
