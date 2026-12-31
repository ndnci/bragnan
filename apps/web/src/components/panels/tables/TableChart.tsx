"use client";

import { Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import type { ChartView } from "@bragnan/client/views";
import type { Schemas } from "@bragnan/sdk";
import { utc } from "@bragnan/client/calendar";
import { IconChartBar, IconChartLine, IconChartPie } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { errorMessage } from "@/lib/errors";
import {
  chosenField,
  MEASURES,
  numberFields,
  partFields,
  PERIODS,
  withoutGaps,
  type Part,
  type Period,
} from "@/lib/tableLooks";
import { useSummary, type Field, type Labels, type TableDetail, type ViewConfig } from "@/lib/tables";
import { Chart } from "../../answer/views/Chart";
import { Select } from "../../Select";
import { Empty } from "../ui";
import { useWords } from "./CellView";
import { KIND_ICONS } from "./kinds";
import type { Viewing } from "./useView";

const SHAPES = { bars: "bar", line: "line", pie: "pie" } as const;
type Shape = keyof typeof SHAPES;
const SHAPE_ICONS = { bars: IconChartBar, line: IconChartLine, pie: IconChartPie } as const;

export const shapeOf = (config: Pick<ViewConfig, "chart">): Shape =>
  config.chart === "line" || config.chart === "pie" ? config.chart : "bars";
export const periodOf = (config: Pick<ViewConfig, "period">): Period => config.period ?? "month";

/** What the chart of a table measures; nothing when it counts its rows. */
export function measureOf(config: Pick<ViewConfig, "measure">, fields: readonly Field[]) {
  const field = numberFields(fields).find((f) => f.key === config.measure?.field);
  return field && config.measure ? { field, measure: config.measure.measure } : null;
}

const isDay = (field: Field) => field.kind === "date" || field.kind === "date_time";

/** The name of a group: a choice, a month, a person… */
function usePartName(field: Field, period: Period, labels: Labels) {
  const t = useTranslations("tables");
  const format = useFormatter();
  const words = useWords();
  return (value: string | null) => {
    if (value === null) return t("without");
    if (isDay(field)) {
      const at = utc(value);
      if (period === "year") return format.dateTime(at, { year: "numeric", timeZone: "UTC" });
      if (period === "month")
        return format.dateTime(at, { month: "short", year: "numeric", timeZone: "UTC" });
      return format.dateTime(at, { dateStyle: "medium", timeZone: "UTC" });
    }
    if (field.kind === "checkbox") return t(value === "true" ? "yes" : "no");
    if (field.kind === "choice" || field.kind === "tags") return words({ ...field, kind: "choice" }, value);
    return labels[value] ?? (field.kind === "text" ? value : t("gone"));
  };
}

/** The rows as a chart: what they are put together by, and what is counted of them. */
export function TableChart({
  table,
  config,
  filter,
}: {
  table: TableDetail;
  config: ViewConfig;
  filter: ViewConfig["filter"];
}) {
  const tc = useTranslations();
  const by = chosenField(partFields(table.fields), config.group_by);
  const period = periodOf(config);
  const measured = measureOf(config, table.fields);
  const summary = useSummary(
    table.id,
    {
      ...filter,
      group_by: by?.key,
      period,
      measures: measured ? [{ field: measured.field.key, measure: measured.measure }] : [],
    },
    !!by,
  );
  if (!by) return null;
  if (summary.isError && !summary.data) return <Alert color="red">{errorMessage(summary.error, tc)}</Alert>;
  if (!summary.data) return <Skeleton height={300} radius="lg" />;
  return <DrawnChart fields={table.fields} config={config} summary={summary.data} />;
}

/** The chart of what was counted already: for visitors, who read no table. */
export function DrawnChart({
  fields,
  config,
  summary,
}: {
  fields: readonly Field[];
  config: Pick<ViewConfig, "chart" | "group_by" | "period" | "measure">;
  summary: Schemas["TableSummary"];
}) {
  const by = chosenField(partFields(fields), config.group_by);
  return by ? <Counted by={by} fields={fields} config={config} summary={summary} /> : null;
}

function Counted({
  by,
  fields,
  config,
  summary,
}: {
  by: Field;
  fields: readonly Field[];
  config: Pick<ViewConfig, "chart" | "group_by" | "period" | "measure">;
  summary: Schemas["TableSummary"];
}) {
  const t = useTranslations("tables");
  const period = periodOf(config);
  const shape = shapeOf(config);
  const measured = measureOf(config, fields);
  const nameOf = usePartName(by, period, summary.labels);
  const groups: Part[] = summary.groups.map((g) => ({
    value: g.value ?? null,
    amount: measured ? (g.measures[0] ?? null) : g.count,
  }));
  const nothing = !measured || measured.measure === "sum" ? 0 : null;
  const parts = isDay(by) && shape !== "pie" ? withoutGaps(groups, period, nothing) : groups;
  if (!parts.some((p) => p.amount)) return <Empty>{t("looks.nothingToDraw")}</Empty>;
  const what = measured
    ? t(`looks.measureOf.${measured.measure}`, { field: measured.field.name })
    : t("looks.count");
  const { currency, unit, decimals } = measured?.field.options ?? {};
  const chart: ChartView = {
    type: SHAPES[shape],
    title: t("looks.chartOf", { what, by: by.name }),
    labels: parts.map((p) => nameOf(p.value)),
    series: [{ name: what, values: parts.map((p) => p.amount) }],
    unit: (measured?.field.kind === "money" ? currency : unit) ?? undefined,
    decimals: measured ? (decimals ?? undefined) : 0,
  };
  return <Chart {...chart} />;
}

/** What is chosen for the chart, beside the search and the filters. */
export function ChartChoices({ table, viewing }: { table: TableDetail; viewing: Viewing }) {
  const t = useTranslations("tables");
  const { config } = viewing;
  const by = chosenField(partFields(table.fields), config.group_by);
  const measured = measureOf(config, table.fields);
  return (
    <>
      <Select
        size="xs"
        className="w-[130px]"
        label={t("looks.shape")}
        allowDeselect={false}
        value={shapeOf(config)}
        data={(Object.keys(SHAPES) as Shape[]).map((value) => {
          const Icon = SHAPE_ICONS[value];
          return { value, label: t(`looks.shapes.${value}`), icon: <Icon size={13} aria-hidden="true" /> };
        })}
        onChange={(chart) => chart && viewing.change({ chart })}
      />
      <Select
        size="xs"
        className="min-w-[150px]"
        label={t("looks.measure")}
        allowDeselect={false}
        value={measured ? `${measured.measure}:${measured.field.key}` : "count"}
        data={[
          { value: "count", label: t("looks.count") },
          ...numberFields(table.fields).flatMap((f) => {
            const Icon = KIND_ICONS[f.kind];
            return MEASURES.map((m) => ({
              value: `${m}:${f.key}`,
              label: t(`looks.measureOf.${m}`, { field: f.name }),
              icon: <Icon size={13} aria-hidden="true" />,
            }));
          }),
        ]}
        onChange={(chosen) => {
          const measure = MEASURES.find((m) => chosen?.startsWith(`${m}:`));
          viewing.change({
            measure: measure && chosen ? { measure, field: chosen.slice(measure.length + 1) } : undefined,
          });
        }}
      />
      <FieldChoice
        label={t("looks.by")}
        fields={partFields(table.fields)}
        value={by}
        onChange={(group_by) => viewing.change({ group_by })}
      />
      {by && isDay(by) && (
        <Select
          size="xs"
          className="w-[130px]"
          label={t("looks.period")}
          allowDeselect={false}
          value={periodOf(config)}
          data={PERIODS.map((value) => ({ value, label: t(`looks.periods.${value}`) }))}
          onChange={(p) => viewing.change({ period: PERIODS.find((one) => one === p) })}
        />
      )}
    </>
  );
}

/** One of the columns that suit what is shown. */
export function FieldChoice({
  label,
  fields,
  value,
  onChange,
}: {
  label: string;
  fields: readonly Field[];
  value: Field | undefined;
  onChange: (key: string) => void;
}) {
  return (
    <Select
      size="xs"
      className="min-w-[150px]"
      label={label}
      allowDeselect={false}
      value={value?.key ?? null}
      data={fields.map((f) => {
        const Icon = KIND_ICONS[f.kind];
        return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
      })}
      onChange={(key) => key && onChange(key)}
    />
  );
}
