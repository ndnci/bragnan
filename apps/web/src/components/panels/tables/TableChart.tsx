"use client";

import { Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import type { Schemas } from "@bragnan/sdk";
import { utc } from "@bragnan/client/calendar";
import {
  IconChartArea,
  IconChartBar,
  IconChartBarPopular,
  IconChartDonut,
  IconChartDots,
  IconChartLine,
  IconChartPie,
  IconChartRadar,
  IconFilter,
  IconGridDots,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { errorMessage } from "@/lib/errors";
import {
  CHART_SHAPES,
  chartAsked,
  chartOf,
  chosenField,
  isDay,
  measureOf,
  numberFields,
  partFields,
  PERIODS,
  periodOf,
  pointFields,
  shapeOf,
  splitFields,
  splitOf,
  splits,
  type ChartLooks,
  type ChartShape,
  type Period,
} from "@bragnan/client/tableChart";
import { MEASURES } from "@bragnan/client/values";
import {
  useSummary,
  type Condition,
  type Field,
  type Labels,
  type TableDetail,
  type ViewConfig,
} from "@/lib/tables";
import { Chart } from "../../answer/views/Chart";
import { Select } from "../../Select";
import { Empty } from "../ui";
import { useWords } from "./CellView";
import { KIND_ICONS } from "./kinds";

const SHAPE_ICONS: Record<ChartShape, Icon> = {
  bars: IconChartBar,
  stacked: IconChartBarPopular,
  line: IconChartLine,
  area: IconChartArea,
  pie: IconChartPie,
  donut: IconChartDonut,
  radar: IconChartRadar,
  funnel: IconFilter,
  heatmap: IconGridDots,
  scatter: IconChartDots,
};

/** The name of a group: a choice, a month, a person… */
function usePartName(labels: Labels) {
  const t = useTranslations("tables");
  const format = useFormatter();
  const words = useWords();
  return (field: Field, period: Period, value: string | null) => {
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
  config: ChartLooks;
  filter: ViewConfig["filter"] & { also?: Condition[] };
}) {
  const tc = useTranslations();
  const asked = chartAsked(config, table.fields);
  const summary = useSummary(table.id, { ...filter, ...asked }, !!asked);
  const t = useTranslations("tables.looks.lacks");
  if (!asked) return <Alert color="orange">{t(shapeOf(config) === "scatter" ? "numbers" : "part")}</Alert>;
  if (summary.isError && !summary.data) return <Alert color="red">{errorMessage(summary.error, tc)}</Alert>;
  if (!summary.data) return <Skeleton height={300} radius="lg" />;
  return (
    <DrawnChart
      fields={table.fields}
      config={config}
      summary={summary.data}
      waits={summary.isPlaceholderData}
    />
  );
}

/** The chart of what was counted already: for visitors, who read no table. */
export function DrawnChart({
  fields,
  config,
  summary,
  waits = false,
}: {
  fields: readonly Field[];
  config: ChartLooks;
  summary: Schemas["TableSummary"];
  /** It was counted for what was chosen before: what was just chosen is on its way. */
  waits?: boolean;
}) {
  const t = useTranslations("tables");
  const nameOf = usePartName(summary.labels);
  const chart = chartOf(fields, config, summary, {
    count: t("looks.count"),
    measured: (measure, field) => t(`looks.measureOf.${measure}`, { field }),
    title: (what, by) => t("looks.chartOf", { what, by }),
    split: (what, by, split) => t("looks.chartOfSplit", { what, by, split }),
    part: nameOf,
    others: t("looks.others"),
  });
  if (!chart && waits) return <Skeleton height={300} radius="lg" />;
  return chart ? <Chart {...chart} /> : <Empty>{t("looks.nothingToDraw")}</Empty>;
}

function columnOption(f: Field) {
  const Icon = KIND_ICONS[f.kind];
  return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
}

/** What is chosen for the chart, beside the search and the filters. */
export function ChartChoices({
  table,
  config,
  wide = false,
  onChange,
}: {
  table: TableDetail;
  config: ChartLooks;
  /** One under the other, as in a form. */
  wide?: boolean;
  onChange: (looks: ChartLooks) => void;
}) {
  const t = useTranslations("tables");
  const size = wide ? "sm" : "xs";
  const width = (narrow: string) => (wide ? "w-full" : narrow);
  const by = chosenField(partFields(table.fields), config.group_by);
  const measured = measureOf(config, table.fields);
  const shape = shapeOf(config);
  const numbers = numberFields(table.fields);
  const second = splitFields(config, table.fields);
  const two = pointFields(config, table.fields);
  return (
    <>
      <Select
        size={size}
        className={width("w-[170px]")}
        label={t("looks.shape")}
        allowDeselect={false}
        value={shape}
        data={CHART_SHAPES.map((value) => {
          const Icon = SHAPE_ICONS[value];
          const off = value === "scatter" && numbers.length < 2;
          return {
            value,
            label: t(`looks.shapes.${value}.name`),
            hint: off ? t("looks.lacks.numbers") : t(`looks.shapes.${value}.about`),
            disabled: off,
            icon: <Icon size={14} aria-hidden="true" />,
          };
        })}
        onChange={(chart) => chart && onChange({ chart })}
      />
      {shape === "scatter" ? (
        <>
          <FieldChoice
            label={t("looks.across")}
            fields={numbers}
            value={two?.[0]}
            wide={wide}
            onChange={(against) => onChange({ against })}
          />
          <FieldChoice
            label={t("looks.up")}
            fields={numbers}
            value={two?.[1]}
            wide={wide}
            onChange={(field) => onChange({ measure: { field, measure: "sum" } })}
          />
        </>
      ) : (
        <>
          <Select
            size={size}
            className={width("min-w-[150px]")}
            label={t("looks.measure")}
            allowDeselect={false}
            value={measured ? `${measured.measure}:${measured.field.key}` : "count"}
            data={[
              { value: "count", label: t("looks.count") },
              ...numbers.flatMap((f) => {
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
              onChange({
                measure: measure && chosen ? { measure, field: chosen.slice(measure.length + 1) } : undefined,
              });
            }}
          />
          <FieldChoice
            label={t("looks.by")}
            fields={partFields(table.fields)}
            value={by}
            wide={wide}
            // The two columns are never the same one.
            onChange={(group_by) =>
              onChange({ group_by, ...(group_by === config.split_by && { split_by: undefined }) })
            }
          />
          {splits(shape) && second.length > 0 && (
            <Select
              size={size}
              className={width("min-w-[150px]")}
              label={t("looks.splitBy")}
              allowDeselect={false}
              value={splitOf(config, table.fields)?.key ?? ""}
              data={[{ value: "", label: t("looks.noSplit") }, ...second.map(columnOption)]}
              onChange={(key) => onChange({ split_by: key || undefined })}
            />
          )}
          {[by, splitOf(config, table.fields)].some((f) => f && isDay(f)) && (
            <Select
              size={size}
              className={width("w-[130px]")}
              label={t("looks.period")}
              allowDeselect={false}
              value={periodOf(config)}
              data={PERIODS.map((value) => ({ value, label: t(`looks.periods.${value}`) }))}
              onChange={(p) => onChange({ period: PERIODS.find((one) => one === p) })}
            />
          )}
        </>
      )}
    </>
  );
}

/** One of the columns that suit what is shown. */
export function FieldChoice({
  label,
  fields,
  value,
  wide = false,
  onChange,
}: {
  label: string;
  fields: readonly Field[];
  value: Field | undefined;
  wide?: boolean;
  onChange: (key: string) => void;
}) {
  return (
    <Select
      size={wide ? "sm" : "xs"}
      className={wide ? "w-full" : "min-w-[150px]"}
      label={label}
      allowDeselect={false}
      value={value?.key ?? null}
      data={fields.map(columnOption)}
      onChange={(key) => key && onChange(key)}
    />
  );
}
