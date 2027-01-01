/** The rows of a table, counted (ADR-0288): the same chart as on the web. */
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { utc } from "@bragnan/client/calendar";
import type { TileConfig } from "@bragnan/client/pages";
import {
  CHART_SHAPES,
  canDraw,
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
import { followed, MEASURES } from "@bragnan/client/values";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Chart } from "../answer/Chart";
import { Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { TileSkeleton, roundOf } from "./Waiting";
import { useWords, type Field, type Labels } from "../tables/cells";
import { useTheme } from "../theme";
import { usePageData } from "./data";
import { TableFields, type Part } from "./fields";
import { WhereField } from "./FollowFields";
import { Failed } from "./parts";

function useTable(id: string | undefined) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["tables", instance?.id, id],
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id: id! } } })),
  });
}

/** The name of a group: a choice, a month, a person… */
function usePartName(labels: Labels) {
  const t = useTranslations("shared.tables");
  const format = useFormatter();
  const words = useWords();
  return (field: Field, period: Period, value: string | null): string => {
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

export function ChartTile({ id, config }: { id: string; config: TileConfig }) {
  const t = useTranslations("shared.tables.looks");
  const td = useTranslations("shared.pages.data");
  const api = useApi();
  const { instance } = useApp();
  const { values } = usePageData();
  const table = useTable(id);
  const fields: Field[] = table.data?.fields ?? [];
  const also = followed(config.where, values);
  // The filter of the view, as the web app keeps it.
  const { filter } = (table.data?.views.find((v) => v.id === config.view_id)?.config ?? {}) as {
    filter?: Schemas["TableFilter"];
  };
  const asked = chartAsked(config, fields) ?? null;
  const body = {
    conditions: filter?.conditions ?? [],
    any: filter?.any ?? false,
    also: (also ?? []) as never[],
    ...asked,
  };
  const summary = useQuery({
    queryKey: ["tables", instance?.id, id, "summary", body],
    enabled: !!asked && !!also,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.POST("/api/v1/tables/{id}/summary", { params: { path: { id } }, body })),
  });
  if (table.isError) return <Failed error={table.error} />;
  if (!table.data) return <TileSkeleton kind="chart" round={roundOf(config)} />;
  if (!asked) return <Notice>{t(shapeOf(config) === "scatter" ? "lacks.numbers" : "lacks.part")}</Notice>;
  // Without what the rows are compared with, all of them would be counted.
  if (!also) return <Note>{td("tableWaits")}</Note>;
  if (summary.isError && !summary.data) return <Failed error={summary.error} />;
  if (!summary.data) return <TileSkeleton kind="chart" round={roundOf(config)} />;
  return <Drawn fields={fields} looks={config} summary={summary.data} />;
}

function Drawn({
  fields,
  looks,
  summary,
}: {
  fields: readonly Field[];
  looks: ChartLooks;
  summary: Schemas["TableSummary"];
}) {
  const t = useTranslations("shared.tables.looks");
  const nameOf = usePartName(summary.labels);
  const chart = chartOf(fields, looks, summary, {
    count: t("count"),
    measured: (measure, field) => t(`measureOf.${measure}`, { field }),
    title: (what, by) => t("chartOf", { what, by }),
    split: (what, by, split) => t("chartOfSplit", { what, by, split }),
    part: nameOf,
    others: t("others"),
  });
  return chart ? <Chart {...chart} /> : <Note>{t("nothingToDraw")}</Note>;
}

/** The table a chart counts, what of it, and how it is drawn, with the chart itself under them. */
export function ChartFields({ config, onChange }: Part) {
  const theme = useTheme();
  const table = useTable(config.table_id).data;
  const { chart, group_by, split_by, against, period, measure, where } = config;
  return (
    <>
      <TableFields
        config={config}
        onChange={(now) => {
          // The columns of another table are others.
          if (now.table_id !== config.table_id) return onChange({ ...now, chart });
          const view = now.view_id !== config.view_id && table?.views.find((v) => v.id === now.view_id);
          // A view that is a chart already says how it is drawn.
          const looks =
            view && view.kind === "chart"
              ? view.config
              : { chart, group_by, split_by, against, period, measure };
          onChange({
            ...now,
            chart: looks.chart ?? undefined,
            group_by: looks.group_by ?? undefined,
            split_by: looks.split_by ?? undefined,
            against: looks.against ?? undefined,
            period: looks.period ?? undefined,
            measure: looks.measure ?? undefined,
          });
        }}
      />
      {table && canDraw(table.fields) && (
        <>
          <Choices fields={table.fields} config={config} onChange={onChange} />
          <WhereField
            table={table.id}
            where={where ?? []}
            onChange={(now) => onChange({ ...config, where: now.length ? now : undefined })}
          />
        </>
      )}
      {config.table_id && (
        <View style={[styles.preview, { borderColor: theme.line }]}>
          <ChartTile id={config.table_id} config={config} />
        </View>
      )}
    </>
  );
}

function Choices({ fields, config, onChange }: Part & { fields: readonly Field[] }) {
  const t = useTranslations("shared.tables.looks");
  const by = chosenField(partFields(fields), config.group_by);
  const measured = measureOf(config, fields);
  const shape = shapeOf(config);
  const numbers = numberFields(fields);
  const second = splitFields(config, fields);
  const split = splitOf(config, fields);
  const two = pointFields(config, fields);
  const columns = (all: readonly Field[]) => all.map((f) => ({ value: f.key, label: f.name }));
  const drawn = (
    <Pick
      titled
      label={t("shape")}
      options={CHART_SHAPES.map((value: ChartShape) => {
        const off = value === "scatter" && numbers.length < 2;
        return {
          value,
          label: t(`shapes.${value}.name`),
          note: t(off ? "lacks.numbers" : `shapes.${value}.about`),
          disabled: off,
        };
      })}
      chosen={[shape]}
      onChange={([chart]) => chart && onChange({ ...config, chart })}
    />
  );
  if (shape === "scatter")
    return (
      <>
        {drawn}
        <Pick
          titled
          label={t("across")}
          options={columns(numbers)}
          chosen={two ? [two[0].key] : []}
          onChange={([key]) => key && onChange({ ...config, against: key })}
        />
        <Pick
          titled
          label={t("up")}
          options={columns(numbers)}
          chosen={two ? [two[1].key] : []}
          onChange={([field]) => field && onChange({ ...config, measure: { field, measure: "sum" } })}
        />
      </>
    );
  return (
    <>
      {drawn}
      <Pick
        titled
        label={t("measure")}
        options={[
          { value: "", label: t("count") },
          ...numbers.flatMap((f) =>
            MEASURES.map((m) => ({ value: `${m}:${f.key}`, label: t(`measureOf.${m}`, { field: f.name }) })),
          ),
        ]}
        chosen={[measured ? `${measured.measure}:${measured.field.key}` : ""]}
        onChange={([chosen]) => {
          const measure = MEASURES.find((m) => chosen?.startsWith(`${m}:`));
          onChange({
            ...config,
            measure: measure && chosen ? { measure, field: chosen.slice(measure.length + 1) } : undefined,
          });
        }}
      />
      <Pick
        titled
        label={t("by")}
        options={columns(partFields(fields))}
        chosen={by ? [by.key] : []}
        // The two columns are never the same one.
        onChange={([key]) =>
          key &&
          onChange({
            ...config,
            group_by: key,
            split_by: key === config.split_by ? undefined : config.split_by,
          })
        }
      />
      {splits(shape) && second.length > 0 && (
        <Pick
          titled
          label={t("splitBy")}
          options={[{ value: "", label: t("noSplit") }, ...columns(second)]}
          chosen={[split?.key ?? ""]}
          onChange={([key]) => onChange({ ...config, split_by: key || undefined })}
        />
      )}
      {[by, split].some((f) => f && isDay(f)) && (
        <Pick
          titled
          label={t("period")}
          options={PERIODS.map((value) => ({ value, label: t(`periods.${value}`) }))}
          chosen={[periodOf(config)]}
          onChange={([p]) => onChange({ ...config, period: PERIODS.find((one) => one === p) })}
        />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  preview: { borderWidth: 1, borderRadius: 14, padding: 12 },
});
