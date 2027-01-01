"use client";

import { useTranslations } from "next-intl";
import type { TileConfig } from "@bragnan/client/pages";
import { canDraw } from "@bragnan/client/tableChart";
import { followed } from "@bragnan/client/values";
import { errorMessage } from "@/lib/errors";
import { useTable, type Condition } from "@/lib/tables";
import { Alert } from "../Alert";
import { ChartChoices, TableChart } from "../panels/tables/TableChart";
import { configOf } from "../panels/tables/useView";
import { TileSkeleton } from "./Waiting";
import { isRound } from "@bragnan/client/pageShape";
import { usePageData } from "./data";
import { TableFields } from "./fields";
import { WhereField } from "./FollowFields";

/** The rows of a table, counted, as they are now (ADR-0288). */
export function ChartTile({ id, config }: { id: string; config: TileConfig }) {
  const tc = useTranslations();
  const td = useTranslations("pages.data");
  const tl = useTranslations("tables.looks.lacks");
  const { values } = usePageData();
  const table = useTable(id);
  if (table.isError && !table.data) return <Alert color="red">{errorMessage(table.error, tc)}</Alert>;
  if (!table.data) return <TileSkeleton kind="chart" round={isRound("chart", config)} />;
  if (!canDraw(table.data.fields)) return <Alert color="orange">{tl("part")}</Alert>;
  const also = followed(config.where, values) as Condition[] | null;
  // Without what the rows are compared with, all of them would be counted.
  if (!also) return <p className="m-0 text-sm text-muted">{td("tableWaits")}</p>;
  const { filter } = configOf(table.data.views.find((v) => v.id === config.view_id));
  return (
    <TableChart table={table.data} config={config} filter={also.length ? { ...filter, also } : filter} />
  );
}

/** The table a chart counts, what of it, and how it is drawn, with the chart itself under them. */
export function ChartFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.chart");
  const table = useTable(config.table_id).data;
  const { chart, group_by, split_by, against, period, measure, where } = config;
  return (
    <>
      <TableFields
        config={config}
        errors={errors}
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
          <ChartChoices
            wide
            table={table}
            config={config}
            onChange={(looks) => onChange({ ...config, ...looks })}
          />
          <WhereField
            table={table.id}
            where={where ?? []}
            error={errors.where}
            onChange={(now) => onChange({ ...config, where: now.length ? now : undefined })}
          />
        </>
      )}
      {config.table_id && (
        <section aria-label={t("preview")} className="rounded-xl border border-line p-3">
          <ChartTile id={config.table_id} config={config} />
        </section>
      )}
    </>
  );
}
