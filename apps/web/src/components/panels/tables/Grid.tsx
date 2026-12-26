"use client";

import { ActionIcon, Checkbox, Menu, Tooltip } from "@mantine/core";
import {
  IconArrowDown,
  IconArrowLeft,
  IconArrowRight,
  IconArrowsMaximize,
  IconArrowUp,
  IconDots,
  IconEyeOff,
  IconFilter,
  IconPencil,
  IconPlus,
  IconTrash,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { confirmAction } from "@/lib/confirm";
import {
  titleField,
  useDeleteField,
  useSaveRows,
  useUpdateField,
  type Cell,
  type Field,
  type Labels,
  type Row,
  type TableDetail,
} from "@/lib/tables";
import { useHoldsEscape } from "../../FormModal";
import { useNotify } from "../ui";
import { CellEditor } from "./CellEditor";
import { CellView, useNumbers, useWords } from "./CellView";
import { isNumber, KIND_ICONS } from "./kinds";
import { turnSort, type Viewing } from "./useView";

/** What is typed is written when the cell is left; what is picked is written at once. */
const TYPED = new Set<Field["kind"]>(["text", "url", "email", "phone", "number", "money"]);
/** Too large for a cell: it is written in the window of the row. */
const APART = new Set<Field["kind"]>(["long_text"]);

export type Lot = { key: string; name: string | null; count: number | null; rows: Row[] };

export function Grid({
  table,
  fields,
  lots,
  labels,
  viewing,
  sums,
  total,
  chosen,
  onChoose,
  onOpen,
  onEditField,
  onFilter,
}: {
  table: TableDetail;
  /** The columns on screen. */
  fields: Field[];
  /** The rows, in the groups of the view, or all in one without a name. */
  lots: Lot[];
  labels: Labels;
  viewing: Viewing;
  /** The sum of the columns that have numbers, over every row found. */
  sums: Record<string, number | null>;
  total: number;
  chosen: ReadonlySet<string>;
  onChoose: (rows: ReadonlySet<string>) => void;
  onOpen: (row: string) => void;
  /** Changes a column, or adds one. */
  onEditField: (field: Field | null) => void;
  onFilter: (field: Field) => void;
}) {
  const t = useTranslations("tables");
  const words = useWords();
  const number = useNumbers();
  const [editing, setEditing] = useState<{ row: string; field: string } | null>(null);
  const edits = table.can_edit;
  const name = titleField(table.fields);
  const rows = lots.flatMap((l) => l.rows);
  const all = rows.length > 0 && rows.every((r) => chosen.has(r.id));
  const some = rows.some((r) => chosen.has(r.id));
  const sort = viewing.config.sort[0];
  const span = fields.length + 1 + (edits ? 1 : 0);

  const toggle = (id: string, on: boolean) => {
    const now = new Set(chosen);
    if (on) now.add(id);
    else now.delete(id);
    onChoose(now);
  };

  return (
    <div className="overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-sm" data-testid="table-rows">
        <caption className="sr-only">{table.name}</caption>
        <thead>
          <tr className="border-b border-line bg-surface">
            <th scope="col" className="w-0 px-3 py-2">
              {edits ? (
                <Checkbox
                  size="xs"
                  aria-label={t("chooseAll")}
                  checked={all}
                  indeterminate={some && !all}
                  onChange={(e) => onChoose(new Set(e.currentTarget.checked ? rows.map((r) => r.id) : []))}
                />
              ) : (
                <span className="sr-only">{t("open")}</span>
              )}
            </th>
            {fields.map((f, i) => (
              <Header
                key={f.id}
                table={table}
                field={f}
                viewing={viewing}
                sorted={sort?.field === f.key ? (sort.descending ? "descending" : "ascending") : null}
                before={fields[i - 1]}
                after={fields[i + 1]}
                onEdit={() => onEditField(f)}
                onFilter={() => onFilter(f)}
              />
            ))}
            {edits && (
              <th scope="col" className="w-0 px-2 py-1">
                <Tooltip label={t("fields.add")}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    size="sm"
                    aria-label={t("fields.add")}
                    onClick={() => onEditField(null)}
                  >
                    <IconPlus size={15} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
              </th>
            )}
          </tr>
        </thead>
        {lots.map((lot) => (
          <tbody key={lot.key} className="border-b border-line last:border-b-0">
            {lot.name !== null && (
              <tr className="border-b border-line bg-surface">
                <th
                  colSpan={span}
                  scope="rowgroup"
                  className="px-3 py-1.5 text-start text-xs font-semibold"
                  dir="auto"
                >
                  {lot.name || t("without")}
                  {lot.count !== null && <span className="ms-2 font-normal text-muted">{lot.count}</span>}
                </th>
              </tr>
            )}
            {lot.rows.map((row) => {
              const title = (name && words(name, row.cells[name.key], labels)) || t("untitled");
              return (
                <tr
                  key={row.id}
                  data-testid="table-row"
                  className={`border-b border-line last:border-b-0 ${chosen.has(row.id) ? "bg-surface" : "hover:bg-surface"}`}
                >
                  <td className="px-3 py-1 align-middle">
                    <span className="flex items-center gap-1.5">
                      {edits && (
                        <Checkbox
                          size="xs"
                          aria-label={t("choose", { name: title })}
                          checked={chosen.has(row.id)}
                          onChange={(e) => toggle(row.id, e.currentTarget.checked)}
                        />
                      )}
                      <Tooltip label={t("open")}>
                        <ActionIcon
                          variant="subtle"
                          color="gray"
                          size="sm"
                          aria-label={t("openRow", { name: title })}
                          onClick={() => onOpen(row.id)}
                        >
                          <IconArrowsMaximize size={13} aria-hidden="true" />
                        </ActionIcon>
                      </Tooltip>
                    </span>
                  </td>
                  {fields.map((f) => (
                    <GridCell
                      key={f.id}
                      table={table}
                      row={row}
                      field={f}
                      title={title}
                      labels={labels}
                      editing={editing?.row === row.id && editing.field === f.key}
                      onEdit={(on) => {
                        if (on && APART.has(f.kind)) onOpen(row.id);
                        else if (on) setEditing({ row: row.id, field: f.key });
                        // Another cell may be open already: only this one closes.
                        else setEditing((now) => (now?.row === row.id && now.field === f.key ? null : now));
                      }}
                    />
                  ))}
                  {edits && <td />}
                </tr>
              );
            })}
          </tbody>
        ))}
        <tfoot>
          <tr className="border-t border-line bg-surface text-xs text-muted">
            <td className="px-3 py-2" />
            {fields.map((f, i) => {
              const sum = sums[f.key];
              return (
                <td
                  key={f.id}
                  className={`whitespace-nowrap px-3 py-2 tabular-nums ${isNumber(f.kind) ? "text-end" : ""}`}
                >
                  {typeof sum === "number"
                    ? t("sum", { value: number(f, sum) })
                    : i === 0
                      ? t("rows", { count: total })
                      : null}
                </td>
              );
            })}
            {edits && <td />}
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

function Header({
  table,
  field,
  viewing,
  sorted,
  before,
  after,
  onEdit,
  onFilter,
}: {
  table: TableDetail;
  field: Field;
  viewing: Viewing;
  sorted: "ascending" | "descending" | null;
  before: Field | undefined;
  after: Field | undefined;
  onEdit: () => void;
  onFilter: () => void;
}) {
  const t = useTranslations("tables");
  const update = useUpdateField(table.id);
  const remove = useDeleteField(table.id);
  const notify = useNotify();
  const Kind = KIND_ICONS[field.kind];
  const Arrow = sorted === "descending" ? IconArrowDown : IconArrowUp;
  const { config, change } = viewing;
  /** On the other side of a neighbour, before what comes after it. */
  const move = (to: Field, side: -1 | 1) => {
    const beyond = table.fields[table.fields.findIndex((f) => f.id === to.id) + side];
    const position = beyond ? (to.position + beyond.position) / 2 : to.position + side;
    update.mutate({ field: field.id, position }, { onError: notify.error });
  };
  const askDelete = async () => {
    const yes = await confirmAction({
      message: t("fields.deleteConfirm", { name: field.name }),
      confirmLabel: t("fields.delete"),
    });
    if (yes) remove.mutate(field.id, { onError: notify.error });
  };
  return (
    <th
      scope="col"
      aria-sort={sorted ?? undefined}
      className="whitespace-nowrap px-3 py-1 text-start text-xs font-medium text-muted"
    >
      <span className={`flex items-center gap-1 ${isNumber(field.kind) ? "justify-end" : ""}`}>
        <button
          type="button"
          className={`inline-flex cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 font-medium hover:text-ink ${sorted ? "text-ink" : "text-muted"}`}
          onClick={() => change({ sort: turnSort(config, field.key) })}
        >
          <Kind size={14} stroke={1.7} aria-hidden="true" />
          <span dir="auto">{field.name}</span>
          {sorted && <Arrow size={13} aria-hidden="true" />}
        </button>
        <Menu position="bottom-end" withinPortal>
          <Tooltip label={t("fields.more", { name: field.name })}>
            <Menu.Target>
              <ActionIcon
                variant="subtle"
                color="gray"
                size="sm"
                aria-label={t("fields.more", { name: field.name })}
              >
                <IconDots size={14} aria-hidden="true" />
              </ActionIcon>
            </Menu.Target>
          </Tooltip>
          <Menu.Dropdown>
            <Menu.Item
              leftSection={<IconArrowUp size={14} aria-hidden="true" />}
              onClick={() => change({ sort: [{ field: field.key, descending: false }] })}
            >
              {t("sortUp")}
            </Menu.Item>
            <Menu.Item
              leftSection={<IconArrowDown size={14} aria-hidden="true" />}
              onClick={() => change({ sort: [{ field: field.key, descending: true }] })}
            >
              {t("sortDown")}
            </Menu.Item>
            <Menu.Item leftSection={<IconFilter size={14} aria-hidden="true" />} onClick={onFilter}>
              {t("filterBy")}
            </Menu.Item>
            <Menu.Item
              leftSection={<IconEyeOff size={14} aria-hidden="true" />}
              onClick={() => change({ hidden: [...config.hidden, field.key] })}
            >
              {t("hide")}
            </Menu.Item>
            {table.can_edit && (
              <>
                <Menu.Divider />
                <Menu.Item leftSection={<IconPencil size={14} aria-hidden="true" />} onClick={onEdit}>
                  {t("fields.edit")}
                </Menu.Item>
                {before && (
                  <Menu.Item
                    leftSection={<IconArrowLeft size={14} className="rtl:rotate-180" aria-hidden="true" />}
                    onClick={() => move(before, -1)}
                  >
                    {t("fields.before")}
                  </Menu.Item>
                )}
                {after && (
                  <Menu.Item
                    leftSection={<IconArrowRight size={14} className="rtl:rotate-180" aria-hidden="true" />}
                    onClick={() => move(after, 1)}
                  >
                    {t("fields.after")}
                  </Menu.Item>
                )}
                <Menu.Item
                  color="red"
                  leftSection={<IconTrash size={14} aria-hidden="true" />}
                  onClick={() => void askDelete()}
                >
                  {t("fields.delete")}
                </Menu.Item>
              </>
            )}
          </Menu.Dropdown>
        </Menu>
      </span>
    </th>
  );
}

function GridCell({
  table,
  row,
  field,
  title,
  labels,
  editing,
  onEdit,
}: {
  table: TableDetail;
  row: Row;
  field: Field;
  title: string;
  labels: Labels;
  editing: boolean;
  onEdit: (on: boolean) => void;
}) {
  const t = useTranslations("tables");
  const save = useSaveRows(table.id);
  const notify = useNotify();
  const words = useWords();
  const value = row.cells[field.key];
  const can = table.can_edit && field.kind !== "formula";
  const write = (given: Cell) => {
    if (JSON.stringify(given ?? null) === JSON.stringify(value ?? null)) return;
    save.mutate([{ id: row.id, cells: { [field.key]: given ?? null } }], { onError: notify.error });
  };
  if (editing)
    return (
      <td className="min-w-[180px] px-1.5 py-1 align-middle">
        <InPlace {...{ table, field, value, labels, write }} onDone={() => onEdit(false)} />
      </td>
    );
  if (field.kind === "checkbox")
    return (
      <td className="px-3 py-1.5 align-middle">
        <Checkbox
          size="xs"
          checked={value === true}
          disabled={!can}
          data-reason-shown
          aria-label={`${field.name}, ${title}`}
          onChange={(e) => write(e.currentTarget.checked)}
        />
      </td>
    );
  return (
    <td
      className={`px-3 py-1.5 align-middle ${isNumber(field.kind) ? "text-end" : "text-start"} ${can ? "cursor-text" : "text-muted"}`}
      onClick={can ? () => onEdit(true) : undefined}
    >
      <span className="flex items-center gap-1">
        <span
          className={`block min-w-0 max-w-[320px] flex-1 truncate ${field.kind === "text" ? "text-ink" : ""}`}
        >
          <CellView field={field} value={value} labels={labels} />
        </span>
        {can && (
          <button
            type="button"
            className="sr-only focus:not-sr-only"
            aria-label={t("editCell", {
              field: field.name,
              row: title,
              value: words(field, value, labels) || t("nothing"),
            })}
            onClick={(e) => {
              e.stopPropagation();
              onEdit(true);
            }}
          >
            <IconPencil size={13} aria-hidden="true" />
          </button>
        )}
      </span>
    </td>
  );
}

/** The cell being written, where it is. */
function InPlace({
  table,
  field,
  value,
  labels,
  write,
  onDone,
}: {
  table: TableDetail;
  field: Field;
  value: Cell;
  labels: Labels;
  write: (value: Cell) => void;
  onDone: () => void;
}) {
  const [draft, setDraft] = useState<Cell>(value);
  const box = useRef<HTMLDivElement>(null);
  const over = useRef(false);
  const typed = TYPED.has(field.kind);
  const end = (keep: boolean) => {
    if (over.current) return;
    over.current = true;
    if (keep && typed) write(draft === "" ? null : draft);
    onDone();
  };
  useHoldsEscape(true, () => end(false));
  useEffect(() => {
    box.current?.querySelector<HTMLElement>("input:not([type=hidden]),button")?.focus();
  }, []);
  return (
    <div
      ref={box}
      onKeyDown={(e: KeyboardEvent) => {
        if (e.key === "Enter" && typed && !e.nativeEvent.isComposing) {
          e.preventDefault();
          end(true);
        }
      }}
      onBlur={(e) => {
        if (typed && !e.currentTarget.contains(e.relatedTarget)) end(true);
      }}
    >
      <CellEditor
        field={field}
        value={typed ? draft : value}
        labels={labels}
        workspaceId={table.workspace_id}
        onChange={(v) => (typed ? setDraft(v) : write(v))}
      />
    </div>
  );
}
