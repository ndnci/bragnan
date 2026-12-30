"use client";

import { Alert } from "@/components/Alert";
import { useFormatter, useTranslations } from "next-intl";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useRows, useTable, type Row, type TableDetail, type View } from "@/lib/tables";
import { CellView } from "../panels/tables/CellView";
import { TableChart } from "../panels/tables/TableChart";
import { configOf, shownFields } from "../panels/tables/useView";
import { Empty, ListSkeleton } from "../panels/ui";

/** Rows and columns on a page: all of them are on the screen of the table. */
const ROWS = 30;
const COLUMNS = 6;

/** A table, or one of its views, as it is now. */
export function TableTile({ id, view }: { id: string; view?: string }) {
  const tc = useTranslations();
  const table = useTable(id);
  if (table.isError && !table.data) return <Alert color="red">{errorMessage(table.error, tc)}</Alert>;
  if (!table.data) return <ListSkeleton rows={3} />;
  const shown = table.data.views.find((v) => v.id === view);
  return shown?.kind === "chart" ? (
    <TableChart table={table.data} config={configOf(shown)} filter={configOf(shown).filter} />
  ) : (
    <Rows table={table.data} view={shown} />
  );
}

function Rows({ table, view }: { table: TableDetail; view: View | undefined }) {
  const t = useTranslations("pages.tile");
  const tt = useTranslations("tables");
  const tc = useTranslations();
  const format = useFormatter();
  const go = useUi((s) => s.go);
  const config = configOf(view);
  const found = useRows(table.id, { filter: config.filter, sort: config.sort, limit: ROWS, offset: 0 });
  const fields = shownFields(table.fields, config).slice(0, COLUMNS);
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <ListSkeleton rows={3} />;
  const { labels, total } = found.data;
  const rows = found.data.rows as Row[];
  if (rows.length === 0) return <Empty>{tt("empty")}</Empty>;
  return (
    <>
      <table className="w-max min-w-full border-collapse text-[13px]">
        <thead>
          <tr>
            {fields.map((f) => (
              <th
                key={f.id}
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
              className="cursor-pointer border-0 border-t border-solid border-line hover:bg-[color-mix(in_srgb,var(--accent)_7%,transparent)]"
              onClick={(e) => {
                if (!(e.target as HTMLElement).closest("a, button"))
                  go({ panel: "tables", table: table.id, row: r.id });
              }}
            >
              {fields.map((f, i) => (
                <td key={f.id} className="max-w-[240px] truncate px-2 py-1.5 align-top" dir="auto">
                  {i === 0 ? (
                    <button
                      type="button"
                      className="max-w-full cursor-pointer truncate text-start"
                      onClick={() => go({ panel: "tables", table: table.id, row: r.id })}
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
          {t("firstRows", { shown: format.number(rows.length), total: format.number(total) })}
        </p>
      )}
    </>
  );
}
