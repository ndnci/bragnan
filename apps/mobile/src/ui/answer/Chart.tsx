import { useMemo, useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import Svg, { Circle, G, Line as Stroke, Path, Rect, Text as Ink } from "react-native-svg";
import { useLocale, useTranslations } from "use-intl";
import {
  chartTable,
  heatOf,
  labelOf,
  liesDown,
  longestOf,
  mix,
  partsOf,
  seriesOf,
  type Series,
} from "@bragnan/client/chart";
import {
  axisNumbers,
  every,
  funnel,
  plotBars,
  plotLines,
  plotPoints,
  onTwoLines,
  radar,
  slices,
  type Box,
} from "@bragnan/client/plot";
import type { ChartView } from "@bragnan/client/views";
import { useTheme } from "../theme";
import { useAnswer, useWrite } from "./context";
import { Act, Frame, Small, useWidth } from "./parts";
import { Table } from "./Table";
import { Text } from "@/ui/Text";

const HEIGHT = 230;
const SIZE = 11;

/** A chart with its numbers one press away: what is drawn can also be read, sorted and shared. */
export function Chart(chart: ChartView) {
  const t = useTranslations("views");
  const { scope } = useAnswer();
  const [asTable, setAsTable] = useState(false);
  const series = useMemo(
    () => seriesOf(chart, scope, { series: (n) => t("series", { n }), value: t("value") }),
    [chart, scope, t],
  );
  return (
    <Frame
      title={chart.title}
      bare={asTable}
      actions={<Act label={t(asTable ? "asChart" : "asTable")} onPress={() => setAsTable(!asTable)} />}
    >
      {asTable ? (
        <Table {...chartTable(chart, series, { seriesName: t("seriesName") })} />
      ) : (
        <Drawn chart={chart} series={series} />
      )}
    </Frame>
  );
}

function Drawn({ chart, series }: { chart: ChartView; series: Series[] }) {
  const t = useTranslations("views");
  const [width, measure] = useWidth();
  if (chart.type === "heatmap") return <Heat chart={chart} series={series} />;
  const kind = { chart, series, width };
  return (
    <View
      onLayout={measure}
      style={styles.drawn}
      accessible={false}
      accessibilityLabel={chart.title ?? t("chart")}
    >
      {width > 0 &&
        (chart.type === "pie" || chart.type === "donut" || chart.type === "funnel" ? (
          <Parts {...kind} />
        ) : chart.type === "radar" ? (
          <Radar {...kind} />
        ) : (
          <Along {...kind} />
        ))}
    </View>
  );
}

interface Kind {
  chart: ChartView;
  series: Series[];
  width: number;
}

/** Lines, areas, bars and points. A press says what is at that place. */
function Along({ chart, series, width }: Kind) {
  const theme = useTheme();
  const write = useWrite();
  const locale = useLocale();
  const [at, setAt] = useState<number | null>(null);
  const names = longestOf(series).points.map(([x], i) => {
    const said = labelOf(chart, x, i);
    return typeof said === "number" && !chart.labels ? write(said) : String(said);
  });
  const bars = chart.type === "bar" || chart.type === "stacked";
  const lying = bars && liesDown(names);
  const beside = lying ? Math.min(width * 0.4, Math.max(...names.map((s) => s.length)) * 6.2 + 8) : 44;
  const height = lying
    ? Math.max(120, names.length * (chart.type === "stacked" ? 32 : 14 + series.length * 16) + 30)
    : HEIGHT;
  // Half of the last name goes past the last place.
  const beyond = bars ? 10 : Math.max(10, (names.at(-1)?.length ?? 0) * 3.1 + 2);
  const box: Box = { left: beside, top: 8, right: width - beyond, bottom: height - 22 };
  const ink = (n: number) => theme.chart[n % theme.chart.length]!;
  const step = every(names, (box.right - box.left) / Math.max(1, names.length));
  const text = { fill: theme.muted, fontSize: SIZE };
  const cut = (s: string) => {
    const room = Math.floor(beside / 6.2);
    return s.length > room ? `${s.slice(0, room - 1)}…` : s;
  };

  let drawn;
  let across: number[];
  if (chart.type === "scatter") {
    // A label has no place between two others: those are read at their rank.
    const placed = chart.labels
      ? series.map((s) => ({
          ...s,
          points: s.points.map(([x, y], i): [number, number | null] => {
            const said = labelOf(chart, x, i);
            return [typeof said === "number" ? said : x, y];
          }),
        }))
      : series;
    const plot = plotPoints(placed, box);
    across = [];
    const say = axisNumbers(
      plot.below.map((m) => m.value),
      locale,
    );
    drawn = (
      <>
        <Marks marks={plot.marks} box={box} />
        {plot.below.map((m) => (
          <Ink fontFamily="Inter-Regular" key={m.value} {...text} x={m.x} y={height - 6} textAnchor="middle">
            {say(m.value)}
          </Ink>
        ))}
        {plot.dots.map((d, i) => (
          <Circle key={i} cx={d.x} cy={d.y} r={4.5} fill={ink(d.series)} stroke={theme.surface} />
        ))}
      </>
    );
  } else if (bars) {
    const plot = plotBars(series, { stacked: chart.type === "stacked", lying }, box);
    across = plot.across;
    const say = axisNumbers(
      plot.marks.map((m) => m.value),
      locale,
    );
    drawn = (
      <>
        {lying ? (
          plot.marks.map((m) => (
            <G key={m.value}>
              <Stroke x1={m.at} x2={m.at} y1={box.top} y2={box.bottom} stroke={theme.line} />
              <Ink fontFamily="Inter-Regular" {...text} x={m.at} y={height - 6} textAnchor="middle">
                {say(m.value)}
              </Ink>
            </G>
          ))
        ) : (
          <Marks marks={plot.marks.map((m) => ({ value: m.value, y: m.at }))} box={box} />
        )}
        {plot.bars.map((b, i) => (
          <Rect
            key={i}
            x={b.x}
            y={b.y}
            width={b.width}
            height={b.height}
            rx={Math.min(3, b.width / 2, b.height / 2)}
            fill={ink(b.series)}
            opacity={at === null || at === b.at ? 1 : 0.4}
          />
        ))}
      </>
    );
  } else {
    const plot = plotLines(series, chart.type === "area", box);
    across = plot.across;
    drawn = (
      <>
        <Marks marks={plot.marks} box={box} />
        {at !== null && across[at] !== undefined && (
          <Stroke x1={across[at]} x2={across[at]} y1={box.top} y2={box.bottom} stroke={theme.muted} />
        )}
        {plot.lines.map((l, i) => (
          <G key={i}>
            {chart.type === "area" && <Path d={l.area} fill={ink(i)} opacity={0.18} />}
            <Path d={l.path} fill="none" stroke={ink(i)} strokeWidth={2} strokeLinecap="round" />
            {l.dots.map(
              (d, n) =>
                d &&
                (names.length <= 16 || n === at) && (
                  <Circle key={n} cx={d[0]} cy={d[1]} r={n === at ? 5 : 3} fill={ink(i)} />
                ),
            )}
          </G>
        ))}
      </>
    );
  }
  // Where a finger goes to read a place: as many parts as it can tell apart.
  const parts = Math.min(40, across.length);
  return (
    <>
      <View>
        <Svg width={width} height={height}>
          {drawn}
          {across.map((p, i) =>
            lying ? (
              <Ink fontFamily="Inter-Regular" key={i} {...text} x={beside - 6} y={p + 4} textAnchor="end">
                {cut(names[i] ?? "")}
              </Ink>
            ) : (
              i % step === 0 && (
                <Ink fontFamily="Inter-Regular" key={i} {...text} x={p} y={height - 6} textAnchor="middle">
                  {names[i]}
                </Ink>
              )
            ),
          )}
        </Svg>
        <View
          style={[
            styles.reach,
            { left: box.left, top: box.top, right: width - box.right, bottom: height - box.bottom },
            lying && styles.down,
          ]}
        >
          {Array.from({ length: parts }, (_, part) => {
            const place =
              parts < across.length ? Math.round((part / (parts - 1)) * (across.length - 1)) : part;
            return (
              <Pressable
                key={part}
                accessibilityRole="button"
                accessibilityLabel={names[place]}
                accessibilityState={{ selected: place === at }}
                onPress={() => setAt(place === at ? null : place)}
                style={styles.part}
              />
            );
          })}
        </View>
      </View>
      {(chart.x?.label || chart.y?.label) && (
        <Small style={styles.center}>{[chart.x?.label, chart.y?.label].filter(Boolean).join(" · ")}</Small>
      )}
      {at !== null && <Text style={[styles.at, { color: theme.text }]}>{names[at]}</Text>}
      {(series.length > 1 || at !== null) && (
        <View style={styles.legend} accessibilityLiveRegion="polite">
          {series.map((s, i) => (
            <Key key={i} color={ink(i)} name={s.name}>
              {at !== null && write(s.points[at]?.[1] ?? 0, chart)}
            </Key>
          ))}
        </View>
      )}
    </>
  );
}

function Marks({ marks, box }: { marks: { value: number; y: number }[]; box: Box }) {
  const theme = useTheme();
  const say = axisNumbers(
    marks.map((m) => m.value),
    useLocale(),
  );
  return marks.map((m) => (
    <G key={m.y}>
      <Stroke x1={box.left} x2={box.right} y1={m.y} y2={m.y} stroke={theme.line} />
      <Ink
        fontFamily="Inter-Regular"
        x={box.left - 6}
        y={m.y + 4}
        fill={theme.muted}
        fontSize={SIZE}
        textAnchor="end"
      >
        {say(m.value)}
      </Ink>
    </G>
  ));
}

/** The name of a colour, and its value when it is known. */
function Key({ color, name, children }: { color: string; name: string; children?: React.ReactNode }) {
  const theme = useTheme();
  return (
    <View style={styles.key}>
      <View style={[styles.swatch, { backgroundColor: color }]} />
      <Text style={[styles.name, { color: theme.text }]}>{name}</Text>
      {children && <Text style={[styles.value, { color: theme.text }]}>{children}</Text>}
    </View>
  );
}

/** A circle, a ring or a funnel, with the name and the value of each part beside its colour. */
function Parts({ chart, series, width }: Kind) {
  const t = useTranslations("views");
  const theme = useTheme();
  const write = useWrite();
  const parts = partsOf(chart, series, t("others"));
  const values = parts.map((p) => p.value);
  const whole = values.reduce((a, b) => a + b, 0);
  const size = Math.min(190, width);
  const hole = chart.type === "donut" ? size / 2 - 28 : 0;
  const wide = chart.type === "funnel" ? Math.min(260, width) : size;
  const paths = chart.type === "funnel" ? funnel(values, wide, size) : slices(values, size / 2, hole);
  return (
    <>
      <Svg width={wide} height={size} style={styles.middle}>
        {paths.map((d, i) => (
          <Path key={i} d={d} fill={theme.chart[i]} stroke={theme.surface} strokeWidth={1.5} />
        ))}
        {hole > 0 && (
          <Ink
            x={size / 2}
            y={size / 2 + 6}
            textAnchor="middle"
            fontSize={17}
            fontFamily="Inter-SemiBold"
            fill={theme.text}
          >
            {write(whole, chart)}
          </Ink>
        )}
      </Svg>
      {parts.map((p, i) => (
        <Key key={i} color={theme.chart[i]!} name={p.name}>
          {write(p.value, chart)}
          {chart.type !== "funnel" && ` · ${write((p.value / whole) * 100, { unit: "%", decimals: 0 })}`}
        </Key>
      ))}
    </>
  );
}

function Radar({ chart, series, width }: Kind) {
  const theme = useTheme();
  const names = longestOf(series).points.map(([x], i) => onTwoLines(String(labelOf(chart, x, i))));
  const beside = Math.min(width * 0.26, Math.max(...names.flat().map((s) => s.length)) * 6.2);
  const radius = Math.max(50, Math.min(105, width / 2 - beside - 8));
  const center: [number, number] = [width / 2, radius + 24];
  const web = radar(series, radius, center);
  return (
    <>
      <Svg width={width} height={radius * 2 + 48}>
        {web.rings.map((d) => (
          <Path key={d} d={d} fill="none" stroke={theme.line} />
        ))}
        {web.spokes.map(([x, y], i) => (
          <Stroke key={i} x1={center[0]} y1={center[1]} x2={x} y2={y} stroke={theme.line} />
        ))}
        {web.shapes.map((d, i) => (
          <G key={i}>
            <Path d={d} fill={theme.chart[i]} opacity={series.length > 1 ? 0.15 : 0.25} />
            <Path d={d} fill="none" stroke={theme.chart[i]} strokeWidth={2} />
          </G>
        ))}
        {web.names.map(([x, y], i) =>
          names[i]!.map((line, n, all) => (
            <Ink
              fontFamily="Inter-Regular"
              key={`${i}-${n}`}
              x={x}
              y={y + 4 + (n - (all.length - 1) / 2) * (SIZE + 2)}
              fill={theme.muted}
              fontSize={SIZE}
              textAnchor={Math.abs(x - center[0]) < 8 ? "middle" : x > center[0] ? "start" : "end"}
            >
              {line}
            </Ink>
          )),
        )}
      </Svg>
      {series.length > 1 && (
        <View style={styles.legend}>
          {series.map((s, i) => (
            <Key key={i} color={theme.chart[i]!} name={s.name} />
          ))}
        </View>
      )}
    </>
  );
}

/** Values as shades of one colour, none too strong for the ink over it: a row per series. */
function Heat({ chart, series }: { chart: ChartView; series: Series[] }) {
  const theme = useTheme();
  const write = useWrite();
  const heat = heatOf(series);
  const names = longestOf(series).points.map(([x], i) => String(labelOf(chart, x, i)));
  const said = series.map((s) => s.points.map(([, y]) => (y === null ? "–" : write(y, chart))));
  const cell = Math.max(40, Math.max(...[...names, ...said.flat()].map((s) => s.length)) * 7 + 12);
  const beside = Math.min(130, Math.max(...series.map((s) => s.name.length)) * 7 + 10);
  return (
    <ScrollView horizontal accessibilityLabel={chart.title}>
      <View style={styles.heat}>
        <View style={styles.heatRow}>
          <View style={{ width: beside }} />
          {names.map((name, i) => (
            <Small key={i} style={[styles.heatText, { width: cell }]}>
              {name}
            </Small>
          ))}
        </View>
        {series.map((s, r) => (
          <View key={r} style={styles.heatRow}>
            <Small style={{ width: beside }}>{s.name}</Small>
            {s.points.map(([, y], i) => (
              <View
                key={i}
                style={[
                  styles.heatCell,
                  { width: cell },
                  y !== null && { backgroundColor: mix(theme.chart[0]!, theme.surface, heat(y)) },
                ]}
              >
                <Text style={[styles.heatText, { color: theme.text }]}>{said[r]![i]}</Text>
              </View>
            ))}
          </View>
        ))}
      </View>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  drawn: { gap: 6, direction: "ltr" },
  reach: { position: "absolute", flexDirection: "row" },
  down: { flexDirection: "column" },
  part: { flex: 1 },
  center: { textAlign: "center" },
  middle: { alignSelf: "center", marginBottom: 4 },
  at: { fontSize: 14, fontWeight: "600" },
  legend: { flexDirection: "row", flexWrap: "wrap", columnGap: 16, rowGap: 4 },
  key: { flexDirection: "row", alignItems: "center", gap: 7, flexShrink: 1 },
  swatch: { width: 11, height: 11, borderRadius: 3 },
  name: { fontSize: 13, flexShrink: 1 },
  value: { fontSize: 13, fontWeight: "600" },
  heat: { gap: 3 },
  heatRow: { flexDirection: "row", alignItems: "center", gap: 3 },
  heatCell: { minHeight: 34, borderRadius: 5, justifyContent: "center" },
  heatText: { fontSize: 12, textAlign: "center" },
});
