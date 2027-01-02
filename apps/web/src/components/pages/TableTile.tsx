"use client";

import { Alert } from "@/components/Alert";
import { useFormatter, useTranslations } from "next-intl";
import { TABLE_COLUMNS, TABLE_ROWS } from "@bragnan/client/pages";
import { followed, type FollowedColumn } from "@bragnan/client/values";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import {
  cellsOf,
  MOST_ROWS,
  useRows,
  useSummary,
  useTable,
  type Cells,
  type Condition,
  type Field,
  type Labels,
  type Row,
  type TableDetail,
  type ViewConfig,
} from "@/lib/tables";
import { chosenField, laneFields } from "@/lib/tableLooks";
import { CellView } from "../panels/tables/CellView";
import { ColumnsView } from "../panels/tables/ColumnsView";
import { TableChart } from "../panels/tables/TableChart";
import { configOf, shownFields } from "../panels/tables/useView";
import { Empty } from "../panels/ui";
import { TileSkeleton } from "./Waiting";
import { usePageData } from "./data";

/** A table, or one of its views, as it is now. */
export function TableTile({
  id,
  view,
  where,
}: {
  id: string;
  view?: string;
  /** Only the rows whose column is what a value of the page is worth (ADR-0285). */
  where?: readonly FollowedColumn[];
}) {
  const tc = useTranslations();
  const t = useTranslations("pages.data");
  const { values } = usePageData();
  const table = useTable(id);
  if (table.isError && !table.data) return <Alert color="red">{errorMessage(table.error, tc)}</Alert>;
  if (!table.data) return <TileSkeleton kind="table" />;
  const shown = table.data.views.find((v) => v.id === view);
  const also = followed(where, values) as Condition[] | null;
  // Without what the rows are compared with, all of them would be there.
  if (!also) return <p className="m-0 text-sm text-muted">{t("tableWaits")}</p>;
  const config = configOf(shown);
  const filter = also.length > 0 ? { ...config.filter, also } : config.filter;
  if (shown?.kind === "chart") return <TableChart table={table.data} config={config} filter={filter} />;
  // Its choice may have been deleted since: its rows are shown all the same.
  const lane =
    shown?.kind === "columns" ? chosenField(laneFields(table.data.fields), config.group_by) : undefined;
  return lane ? (
    <Cards table={table.data} config={{ ...config, filter }} lane={lane} />
  ) : (
    <Rows table={table.data} config={{ ...config, filter }} />
  );
}

/** The rows as cards, moved from a column to another as on the screen of the table. */
function Cards({ table, config, lane }: { table: TableDetail; config: ViewConfig; lane: Field }) {
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const found = useRows(table.id, {
    filter: config.filter,
    sort: config.sort,
    limit: MOST_ROWS,
    offset: 0,
  });
  const summary = useSummary(table.id, { ...config.filter, group_by: lane.key, measures: [] });
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <TileSkeleton kind="table" />;
  return (
    <ColumnsView
      table={table}
      field={lane}
      fields={shownFields(table.fields, config)}
      rows={found.data.rows.map(cellsOf)}
      labels={found.data.labels}
      counts={
        summary.data ? new Map(summary.data.groups.map((g) => [g.value ?? null, g.count] as const)) : null
      }
      total={found.data.total}
      onOpen={(row) => go({ panel: "tables", table: table.id, row })}
    />
  );
}

function Rows({ table, config }: { table: TableDetail; config: ViewConfig }) {
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const found = useRows(table.id, {
    filter: config.filter,
    sort: config.sort,
    limit: TABLE_ROWS,
    offset: 0,
  });
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <TileSkeleton kind="table" />;
  return (
    <TableRows
      fields={shownFields(table.fields, config).slice(0, TABLE_COLUMNS)}
      rows={found.data.rows as Row[]}
      total={found.data.total}
      labels={found.data.labels}
      onOpen={(row) => go({ panel: "tables", table: table.id, row })}
    />
  );
}

/** The first rows of a table. `onOpen` opens one; without it, as for visitors, a row is only read. */
export function TableRows({
  fields,
  rows,
  total,
  labels,
  onOpen,
}: {
  fields: readonly Field[];
  rows: readonly { id: string; cells: Cells }[];
  total: number;
  labels: Labels;
  onOpen?: (row: string) => void;
}) {
  const t = useTranslations("pages.tile");
  const tt = useTranslations("tables");
  const format = useFormatter();
  if (rows.length === 0) return <Empty>{tt("empty")}</Empty>;
  return (
    <>
      <table className="w-max min-w-full border-collapse text-[13px]">
        <thead>
          <tr>
            {fields.map((f) => (
              <th
                key={f.key}
                scope="col"
                className="sticky -top-1 z-[1] whitespace-nowrap bg-surface px-2 py-1.5 text-start text-xs font-medium text-muted"
                dir="auto"
              >
                {f.name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr
              key={r.id}
              className={`border-0 border-t border-solid border-line ${
                onOpen ? "cursor-pointer hover:bg-[color-mix(in_srgb,var(--accent)_7%,transparent)]" : ""
              }`}
              onClick={
                onOpen &&
                ((e) => {
                  if (!(e.target as HTMLElement).closest("a, button")) onOpen(r.id);
                })
              }
            >
              {fields.map((f, i) => (
                <td key={f.key} className="max-w-[240px] truncate px-2 py-1.5 align-top" dir="auto">
                  {i === 0 && onOpen ? (
                    <button
                      type="button"
                      className="max-w-full cursor-pointer truncate text-start"
                      onClick={() => onOpen(r.id)}
                    >
                      <CellView field={f} value={r.cells[f.key]} labels={labels} links={false} />
                      {(r.cells[f.key] ?? "") === "" && <span className="text-muted">–</span>}
                    </button>
                  ) : (
                    <CellView field={f} value={r.cells[f.key]} labels={labels} />
                  )}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {total > rows.length && (
        <p className="m-0 px-2 pt-2 text-xs text-muted">
          {onOpen
            ? t("firstRows", { shown: format.number(rows.length), total: format.number(total) })
            : t("someRows", { shown: format.number(rows.length), total: format.number(total) })}
        </p>
      )}
    </>
  );
}
