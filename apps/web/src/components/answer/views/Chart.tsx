"use client";

import "@mantine/charts/styles.layer.css";
import "./views.css";
import {
  AreaChart,
  BarChart,
  DonutChart,
  FunnelChart,
  LineChart,
  PieChart,
  RadarChart,
  ScatterChart,
} from "@mantine/charts";
import { ActionIcon, Tooltip } from "@mantine/core";
import {
  chartTable,
  heatOf,
  labelOf,
  liesDown,
  longestOf,
  partsOf,
  seriesOf,
  type Series,
} from "@bragnan/client/chart";
import { onTwoLines } from "@bragnan/client/plot";
import type { ChartView } from "@bragnan/client/views";
import { IconChartLine, IconTable } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { Frame, chartColor, useAnswer, useWrite } from "./parts";
import { Table } from "./Table";

const HEIGHT = 260;

/** A chart with its numbers one press away: what is drawn can also be read, sorted and exported. */
export function Chart(chart: ChartView) {
  const t = useTranslations("views");
  const [asTable, setAsTable] = useState(false);
  const { scope } = useAnswer();
  const series = useMemo(
    () => seriesOf(chart, scope, { series: (n) => t("series", { n }), value: t("value") }),
    [chart, scope, t],
  );

  const toggle = (
    <Tooltip label={t(asTable ? "asChart" : "asTable")}>
      <ActionIcon
        variant="subtle"
        color="gray"
        aria-label={t(asTable ? "asChart" : "asTable")}
        onClick={() => setAsTable(!asTable)}
      >
        {asTable ? (
          <IconChartLine size={16} aria-hidden="true" />
        ) : (
          <IconTable size={16} aria-hidden="true" />
        )}
      </ActionIcon>
    </Tooltip>
  );
  if (asTable)
    return (
      <Frame title={chart.title} actions={toggle} bare>
        <Table {...chartTable(chart, series, { seriesName: t("seriesName") })} />
      </Frame>
    );
  return (
    <Frame title={chart.title} actions={toggle}>
      <div dir="ltr" role="group" aria-label={chart.title ?? t("chart")} className="view-chart">
        <Drawn chart={chart} series={series} />
      </div>
    </Frame>
  );
}

function Drawn({ chart, series }: { chart: ChartView; series: Series[] }) {
  const t = useTranslations("views");
  const locale = useLocale();
  const write = useWrite();
  const value = (n: number) => write(n, chart);
  const short = useMemo(
    () => new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 2 }),
    [locale],
  );
  const axis = (n: unknown) => (typeof n === "number" ? short.format(n) : String(n));
  // Things that are counted: no half of one beside the axis.
  const amounts = { tickFormatter: axis, allowDecimals: chart.decimals !== 0 };

  if (chart.type === "pie" || chart.type === "donut" || chart.type === "funnel") {
    const parts = partsOf(chart, series, t("others"));
    const data = parts.map((p, i) => ({ ...p, color: chartColor(i) }));
    const whole = parts.reduce((sum, p) => sum + p.value, 0);
    return (
      <div className="flex flex-wrap items-center justify-center gap-x-8 gap-y-3">
        {chart.type === "funnel" ? (
          <FunnelChart
            data={data}
            size={220}
            strokeColor="var(--surface)"
            valueFormatter={value}
            withTooltip
          />
        ) : chart.type === "pie" ? (
          <PieChart data={data} size={190} strokeColor="var(--surface)" valueFormatter={value} withTooltip />
        ) : (
          <DonutChart
            data={data}
            size={190}
            thickness={28}
            strokeColor="var(--surface)"
            valueFormatter={value}
            chartLabel={value(whole)}
            withTooltip
          />
        )}
        <ul className="view-legend">
          {data.map((p) => (
            <li key={p.name}>
              <span aria-hidden="true" style={{ background: p.color }} />
              <span className="min-w-0 flex-1">{p.name}</span>
              <strong className="tabular-nums">{value(p.value)}</strong>
              {chart.type !== "funnel" && (
                <span className="text-muted tabular-nums">
                  {write((p.value / whole) * 100, { unit: "%", decimals: 0 })}
                </span>
              )}
            </li>
          ))}
        </ul>
      </div>
    );
  }
  if (chart.type === "heatmap") return <Heat chart={chart} series={series} />;

  const shared = {
    h: HEIGHT,
    withLegend: series.length > 1,
    xAxisLabel: chart.x?.label,
    yAxisLabel: chart.y?.label,
  };
  if (chart.type === "scatter")
    return (
      <ScatterChart
        {...shared}
        data={series.map((s, i) => ({
          name: s.name,
          color: chartColor(i),
          data: s.points.flatMap(([x, y], n) => {
            const at = labelOf(chart, x, n);
            return y === null ? [] : [{ x: typeof at === "number" ? at : x, y }];
          }),
        }))}
        dataKey={{ x: "x", y: "y" }}
        labels={{ x: chart.x?.label ?? "x", y: chart.y?.label ?? "y" }}
        valueFormatter={{ x: (n) => write(n), y: value }}
        yAxisProps={{ tickFormatter: axis }}
      />
    );

  const data = longestOf(series).points.map(([x], i) => {
    const at = labelOf(chart, x, i);
    return {
      at: typeof at === "number" && !chart.labels ? write(at) : String(at),
      ...Object.fromEntries(series.map((s, n) => [`s${n}`, s.points[i]?.[1] ?? null])),
    };
  });
  const lines = series.map((s, i) => ({ name: `s${i}`, label: s.name, color: chartColor(i) }));
  if (chart.type === "radar")
    return (
      <>
        <RadarChart
          h={HEIGHT + 20}
          data={data}
          dataKey="at"
          series={lines.map((l) => ({ ...l, opacity: series.length > 1 ? 0.15 : 0.25 }))}
          radarChartProps={{ outerRadius: "50%" }}
          radarProps={{ strokeWidth: 2 }}
          polarAngleAxisProps={{ tick: Corner }}
          withTooltip
        />
        {series.length > 1 && (
          <ul className="view-legend view-legend-row">
            {lines.map((l) => (
              <li key={l.name}>
                <span aria-hidden="true" style={{ background: l.color }} />
                <span>{l.label}</span>
              </li>
            ))}
          </ul>
        )}
      </>
    );
  const common = {
    ...shared,
    data,
    dataKey: "at",
    series: lines,
    valueFormatter: value,
    yAxisProps: { ...amounts, width: 52 },
  };
  if (chart.type === "line" || chart.type === "area") {
    const drawn = { ...common, curveType: "monotone" as const, strokeWidth: 2, withDots: data.length <= 24 };
    return chart.type === "line" ? <LineChart {...drawn} /> : <AreaChart {...drawn} fillOpacity={0.18} />;
  }
  const bars = { ...common, type: chart.type === "stacked" ? ("stacked" as const) : ("default" as const) };
  const names = data.map((d) => d.at);
  if (liesDown(names))
    return (
      <BarChart
        {...bars}
        h={Math.max(HEIGHT, data.length * (chart.type === "stacked" ? 34 : 18 + series.length * 14))}
        orientation="vertical"
        xAxisProps={amounts}
        yAxisProps={{ width: Math.min(170, Math.max(...names.map((s) => s.length)) * 7 + 12) }}
        maxBarWidth={28}
      />
    );
  return <BarChart {...bars} maxBarWidth={44} />;
}

/** A name at a corner of a radar: on two lines when it is long, so that it stays in the picture. */
function Corner({
  x,
  y,
  textAnchor,
  payload,
}: {
  x?: number | string;
  y?: number | string;
  textAnchor?: string;
  payload?: { value?: unknown };
}) {
  const name = String(payload?.value ?? "");
  const lines = onTwoLines(name);
  return (
    <text
      x={x}
      y={Number(y) - (lines.length - 1) * 7}
      textAnchor={textAnchor as "start" | "middle" | "end"}
      dominantBaseline="middle"
      fontSize={11}
      fill="var(--muted)"
    >
      <title>{name}</title>
      {lines.map((line, i) => (
        <tspan key={i} x={x} dy={i ? 14 : 0}>
          {line}
        </tspan>
      ))}
    </text>
  );
}

/** Values as shades of one colour, none too strong for the ink over it: a row per series. */
function Heat({ chart, series }: { chart: ChartView; series: Series[] }) {
  const write = useWrite();
  const heat = heatOf(series);
  return (
    <div className="overflow-x-auto" tabIndex={0} role="group" aria-label={chart.title}>
      <table className="view-heat">
        <thead>
          <tr>
            <td />
            {longestOf(series).points.map(([x], i) => (
              <th key={i} scope="col">
                {labelOf(chart, x, i)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {series.map((s) => (
            <tr key={s.name}>
              <th scope="row">{s.name}</th>
              {s.points.map(([, y], i) => {
                return (
                  <td
                    key={i}
                    style={
                      y === null
                        ? undefined
                        : {
                            background: `color-mix(in srgb, var(--chart-1) ${Math.round(heat(y) * 100)}%, var(--surface))`,
                          }
                    }
                  >
                    {y === null ? "–" : write(y, chart)}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
