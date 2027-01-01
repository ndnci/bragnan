"use client";

import { Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import type { Schemas } from "@bragnan/sdk";
import { utc } from "@bragnan/client/calendar";
import { IconChartBar, IconChartLine, IconChartPie } from "@tabler/icons-react";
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
  shapeOf,
  type ChartLooks,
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

const SHAPE_ICONS = { bars: IconChartBar, line: IconChartLine, pie: IconChartPie } as const;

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
  const summary = useSummary(table.id, { ...filter, ...asked }, !!asked.group_by);
  if (!asked.group_by) return null;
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
  config: ChartLooks;
  summary: Schemas["TableSummary"];
}) {
  const t = useTranslations("tables");
  const nameOf = usePartName(summary.labels);
  const chart = chartOf(fields, config, summary.groups, {
    count: t("looks.count"),
    measured: (measure, field) => t(`looks.measureOf.${measure}`, { field }),
    title: (what, by) => t("looks.chartOf", { what, by }),
    part: nameOf,
  });
  return chart ? <Chart {...chart} /> : <Empty>{t("looks.nothingToDraw")}</Empty>;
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
  return (
    <>
      <Select
        size={size}
        className={width("w-[130px]")}
        label={t("looks.shape")}
        allowDeselect={false}
        value={shapeOf(config)}
        data={CHART_SHAPES.map((value) => {
          const Icon = SHAPE_ICONS[value];
          return { value, label: t(`looks.shapes.${value}`), icon: <Icon size={13} aria-hidden="true" /> };
        })}
        onChange={(chart) => chart && onChange({ chart })}
      />
      <Select
        size={size}
        className={width("min-w-[150px]")}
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
        onChange={(group_by) => onChange({ group_by })}
      />
      {by && isDay(by) && (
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
      data={fields.map((f) => {
        const Icon = KIND_ICONS[f.kind];
        return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
      })}
      onChange={(key) => key && onChange(key)}
    />
  );
}
