"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  titleField,
  useSaveRows,
  type Cells,
  type Field,
  type Labels,
  type Row,
  type TableDetail,
} from "@/lib/tables";
import { Lanes, type Lane } from "../../Lanes";
import { Empty, useNotify } from "../ui";
import { CellView, useWords } from "./CellView";
import { inkOf } from "./kinds";
import { NewRow } from "./RowWindow";

/** The column of the rows that say nothing. */
const NONE = "none";

/** The rows as cards, one column of them for each choice: dragging a card changes its row. */
export function ColumnsView({
  table,
  field,
  fields,
  rows,
  labels,
  counts,
  total,
  onOpen,
}: {
  table: TableDetail;
  /** The choice, or the box, whose values are the columns. */
  field: Field;
  /** The columns of the table that are shown: a card has the first ones that say something. */
  fields: Field[];
  rows: Row[];
  labels: Labels;
  counts: ReadonlyMap<string | null, number> | null;
  total: number;
  onOpen: (row: string) => void;
}) {
  const t = useTranslations("tables");
  const words = useWords();
  const save = useSaveRows(table.id);
  const notify = useNotify();
  const [adding, setAdding] = useState<Cells | null>(null);
  const name = titleField(table.fields);
  const edits = table.can_edit && !table.archived_at;
  const nameOf = (row: Row) => (name && words(name, row.cells[name.key], labels)) || t("untitled");
  const laneOf = (row: Row) => {
    const value = row.cells[field.key];
    if (field.kind === "checkbox") return String(value === true);
    const there = typeof value === "string" && field.options.choices?.some((c) => c.id === value);
    return there ? value : NONE;
  };
  /** What a row of this column holds. */
  const valueOf = (lane: string) =>
    field.kind === "checkbox" ? lane === "true" : lane === NONE ? null : lane;
  const lane = (id: string, title: string, color?: string): Lane<Row> => ({
    id,
    name: title,
    color,
    count: counts?.get(id === NONE ? null : id),
    items: rows.filter((r) => laneOf(r) === id),
  });
  const without = lane(NONE, t("without"));
  const lanes =
    field.kind === "checkbox"
      ? [lane("false", t("no")), lane("true", t("yes"), "var(--ok)")]
      : [
          // Always there to put a card back, unless every row must say something.
          ...(field.required && without.items.length === 0 ? [] : [without]),
          ...(field.options.choices ?? []).map((c) => lane(c.id ?? "", c.name, inkOf(c.color))),
        ];
  return (
    <div className="flex flex-col gap-3">
      {rows.length < total && (
        <Alert color="gray">{t("looks.someOnly", { count: rows.length, total })}</Alert>
      )}
      <Lanes
        lanes={lanes}
        nameOf={nameOf}
        canMove={() => edits}
        refuses={(_, to) => (to === NONE && field.required ? t("missing", { fields: field.name }) : null)}
        onMove={(row, to) =>
          save.mutate([{ id: row.id, cells: { [field.key]: valueOf(to) } }], { onError: notify.error })
        }
        empty={<Empty>{t("looks.noCard")}</Empty>}
        foot={
          edits
            ? (l) => (
                <Button
                  fullWidth
                  size="compact-sm"
                  variant="subtle"
                  color="gray"
                  leftSection={<IconPlus size={14} aria-hidden="true" />}
                  aria-label={t("looks.addIn", { name: l.name })}
                  onClick={() => setAdding({ [field.key]: valueOf(l.id) })}
                >
                  {t("add")}
                </Button>
              )
            : undefined
        }
        card={(row) => {
          const says = fields.filter((f) => {
            const v = row.cells[f.key];
            return (
              f.id !== name?.id &&
              f.id !== field.id &&
              v !== null &&
              v !== undefined &&
              v !== "" &&
              v !== false
            );
          });
          return (
            <button
              type="button"
              data-testid="table-card"
              className="flex w-full cursor-pointer flex-col gap-1.5 px-3 py-2.5 text-start"
              onClick={() => onOpen(row.id)}
            >
              <span
                className={`w-full text-sm font-medium [overflow-wrap:anywhere] ${edits ? "pe-6" : ""}`}
                dir="auto"
              >
                {nameOf(row)}
              </span>
              {says.slice(0, 3).map((f) => (
                <span key={f.id} className="w-full min-w-0 truncate text-xs text-muted">
                  <span className="sr-only">{f.name} </span>
                  <CellView field={f} value={row.cells[f.key]} labels={labels} links={false} />
                </span>
              ))}
            </button>
          );
        }}
      />
      {adding && <NewRow table={table} start={adding} onClose={() => setAdding(null)} />}
    </div>
  );
}
