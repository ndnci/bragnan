"use client";

import { ActionIcon, Button, Checkbox, Menu, Pagination, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useDebouncedValue } from "@mantine/hooks";
import {
  IconArchive,
  IconArchiveOff,
  IconArrowLeft,
  IconColumns3,
  IconDots,
  IconDownload,
  IconFileImport,
  IconFilter,
  IconPencil,
  IconPin,
  IconPinnedOff,
  IconPlus,
  IconSearch,
  IconSparkles,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import { confirmAction } from "@/lib/confirm";
import { download } from "@/lib/download";
import { errorMessage } from "@/lib/errors";
import { usePanelPage } from "@/lib/scrollMemory";
import { usePhone } from "@/lib/screen";
import { useUi } from "@/lib/store";
import { chosenField, dayFields, lacks, laneFields } from "@/lib/tableLooks";
import {
  askedBy,
  cellsOf,
  complete,
  MOST_ROWS,
  PAGE,
  titleField,
  useDeleteRows,
  useDeleteTable,
  useExportTable,
  usePinTable,
  useRows,
  useSaveRows,
  useSummary,
  useTable,
  useTablePins,
  useUpdateTable,
  type Cell,
  type Cells,
  type Field,
  type Labels,
  type Row,
  type TableDetail,
  type View,
} from "@/lib/tables";
import { DisabledReason, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { Empty, ListSkeleton, useNotify } from "../ui";
import { CalendarView } from "./CalendarView";
import { CellEditor } from "./CellEditor";
import { MenuCheck } from "@/components/MenuCheck";
import { CellView, useWords } from "./CellView";
import { ColumnsView } from "./ColumnsView";
import { FieldWindow } from "./FieldWindow";
import { Filters, startOf } from "./Filters";
import { Grid, type Lot } from "./Grid";
import { TableCopy } from "./CopyState";
import { ImportState } from "./ImportState";
import { ImportWindow } from "./ImportWindow";
import { canGroup, isNumber, KIND_ICONS } from "./kinds";
import { LookPicker } from "./LookPicker";
import { TableForm } from "./NewTable";
import { NewRow, RowWindow } from "./RowWindow";
import { ChartChoices, FieldChoice, TableChart } from "./TableChart";
import { TableMark } from "./TableMark";
import { shownFields, useView, type Viewing } from "./useView";
import { ViewTabs } from "./ViewTabs";

/** A table that is open, in one of its views. */
export function TableScreen({ id, view, row }: { id: string; view?: string; row?: string }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const table = useTable(id);
  if (table.isError && !table.data)
    return (
      <div className="flex flex-col items-start gap-3">
        <Alert color="red">{errorMessage(table.error, tc)}</Alert>
        <Button variant="default" onClick={() => go({ panel: "tables" })}>
          {t("all")}
        </Button>
      </div>
    );
  if (!table.data) return <ListSkeleton rows={6} />;
  return <Opened table={table.data} view={view} row={row} />;
}

/**
 * The rows in the groups of the view, which the server gives in the order of the groups. Those on screen while it
 * looks are in another order: a group still comes once.
 */
function useLots(
  rows: Row[],
  field: Field | undefined,
  counts: ReadonlyMap<string | null, number> | null,
): Lot[] {
  const words = useWords();
  if (!field) return [{ key: "all", name: null, count: null, rows }];
  const lots = new Map<string, Lot>();
  for (const row of rows) {
    const value = row.cells[field.key];
    // A box that was never ticked and one that was unticked are the same to people.
    const key = field.kind === "checkbox" ? String(value === true) : typeof value === "string" ? value : "";
    const lot = lots.get(key);
    if (lot) lot.rows.push(row);
    else
      lots.set(key, {
        key,
        name: words(field, field.kind === "checkbox" ? value === true : value),
        count: counts?.get(key || null) ?? null,
        rows: [row],
      });
  }
  return [...lots.values()];
}

function Opened({ table, view: viewId, row }: { table: TableDetail; view?: string; row?: string }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const phone = usePhone();
  // An open row lies over the view it was opened from.
  const [from, setFrom] = useState(viewId);
  if (!row && from !== viewId) setFrom(viewId);
  const view = table.views.find((v) => v.id === from);
  usePanelPage(1, `${table.id}/${from ?? ""}`);
  const viewing = useView(view);
  const { config } = viewing;
  const [search, setSearch] = useState("");
  const [words] = useDebouncedValue(search, 250);
  const [page, setPage] = useState(1);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [filtering, setFiltering] = useState(false);
  const [column, setColumn] = useState<Field | "new" | null>(null);

  const fields = shownFields(table.fields, config);
  // What a view needs may have been deleted since: its rows are shown all the same.
  const kind = lacks(viewing.kind, table.fields) ? "grid" : viewing.kind;
  const lane = kind === "columns" ? chosenField(laneFields(table.fields), config.group_by) : undefined;
  const day = kind === "calendar" ? chosenField(dayFields(table.fields), config.date) : undefined;
  const group =
    kind === "grid" ? table.fields.find((f) => f.key === config.group_by && canGroup(f.kind)) : undefined;
  const asked = askedBy(config, table.fields, words);
  const sort = group
    ? [{ field: group.key, descending: false }, ...asked.sort.filter((s) => s.field !== group.key)]
    : asked.sort;
  // What is looked for changed: its first page.
  const looking = JSON.stringify([asked, group?.key, kind, from]);
  const [lookedFor, setLookedFor] = useState(looking);
  if (lookedFor !== looking) {
    setLookedFor(looking);
    setPage(1);
    setChosen(new Set());
  }
  const rows = useRows(table.id, {
    filter: asked.filter,
    sort,
    limit: lane ? MOST_ROWS : PAGE,
    offset: lane ? 0 : (page - 1) * PAGE,
  });
  const numbers = fields.filter((f) => isNumber(f.kind));
  const summary = useSummary(table.id, {
    ...asked.filter,
    group_by: (lane ?? group)?.key,
    measures: numbers.map((f) => ({ field: f.key, measure: "sum" as const })),
  });
  const sums = Object.fromEntries(
    numbers.map((f, i) => [f.key, summary.data?.total.measures[i] ?? null] as const),
  );
  const counts = summary.data
    ? new Map(summary.data.groups.map((g) => [g.value ?? null, g.count] as const))
    : null;
  const shown = (rows.data?.rows ?? []).map(cellsOf);
  const lots = useLots(shown, group, counts);
  const labels = rows.data?.labels ?? {};
  const total = rows.data?.total ?? 0;
  const pages = kind === "grid" ? Math.ceil(total / PAGE) : 1;
  const narrowed = asked.filter.conditions.length > 0 || !!asked.filter.search;
  const open = (id: string) => go({ panel: "tables", table: table.id, row: id });

  return (
    <div className="flex flex-col gap-4">
      <Head table={table} view={view} viewing={viewing} />
      {table.archived_at && <Alert color="gray">{t("archivedInfo")}</Alert>}
      <ImportState table={table.id} />
      <TableCopy table={table.id} />
      <ViewTabs table={table} view={view} viewing={viewing} />
      <LookPicker fields={table.fields} viewing={viewing} />
      <div className="flex flex-wrap items-end gap-2">
        <TextInput
          className="words"
          size="xs"
          label={t("search")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          value={search}
          onChange={(e) => setSearch(e.currentTarget.value)}
        />
        <Button
          size="xs"
          variant={asked.filter.conditions.length > 0 ? "light" : "default"}
          leftSection={<IconFilter size={14} aria-hidden="true" />}
          onClick={() => setFiltering(true)}
        >
          {asked.filter.conditions.length > 0
            ? t("filter.count", { count: asked.filter.conditions.length })
            : t("filter.button")}
        </Button>
        {(kind === "grid" || kind === "columns") && <Columns table={table} viewing={viewing} />}
        {lane && (
          <FieldChoice
            label={t("looks.laneBy")}
            fields={laneFields(table.fields)}
            value={lane}
            onChange={(group_by) => viewing.change({ group_by })}
          />
        )}
        {day && (
          <FieldChoice
            label={t("looks.dayBy")}
            fields={dayFields(table.fields)}
            value={day}
            onChange={(date) => viewing.change({ date })}
          />
        )}
        {kind === "chart" && <ChartChoices table={table} viewing={viewing} />}
        {kind === "grid" && table.fields.some((f) => canGroup(f.kind)) && (
          <Select
            size="xs"
            className="min-w-[150px]"
            label={t("groupBy")}
            placeholder={t("noGroup")}
            clearable
            value={group?.key ?? null}
            data={table.fields
              .filter((f) => canGroup(f.kind))
              .map((f) => {
                const Icon = KIND_ICONS[f.kind];
                return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
              })}
            onChange={(key) => viewing.change({ group_by: key ?? undefined })}
          />
        )}
      </div>
      {table.can_edit && !table.archived_at && kind !== "chart" && <QuickAdd table={table} />}
      {chosen.size > 0 && kind === "grid" && (
        <Several table={table} chosen={chosen} onOver={() => setChosen(new Set())} />
      )}
      {rows.isError && !rows.data ? (
        <Alert color="red">{errorMessage(rows.error, tc)}</Alert>
      ) : !rows.data ? (
        <ListSkeleton rows={6} />
      ) : lane ? (
        <ColumnsView
          table={table}
          field={lane}
          fields={fields}
          rows={shown}
          labels={labels}
          counts={counts}
          total={total}
          onOpen={open}
        />
      ) : day ? (
        <CalendarView key={day.id} table={table} field={day} filter={asked.filter} onOpen={open} />
      ) : kind === "chart" ? (
        <TableChart table={table} config={config} filter={asked.filter} />
      ) : (
        <>
          {total === 0 && narrowed && <Empty>{t("noRow")}</Empty>}
          {total === 0 && !narrowed && phone && <Empty>{t("empty")}</Empty>}
          {phone ? (
            <Cards table={table} fields={fields} lots={lots} labels={labels} onOpen={open} />
          ) : (
            <Grid
              table={table}
              fields={fields}
              lots={lots}
              labels={labels}
              viewing={viewing}
              sums={sums}
              total={total}
              chosen={chosen}
              onChoose={setChosen}
              onOpen={open}
              onEditField={(f) => setColumn(f ?? "new")}
              onFilter={(f) => {
                viewing.change({
                  filter: {
                    ...config.filter,
                    conditions: [...complete(config.filter.conditions ?? []), startOf(f)],
                  },
                });
                setFiltering(true);
              }}
            />
          )}
          {phone && table.can_edit && (
            <Button
              variant="default"
              leftSection={<IconPlus size={15} aria-hidden="true" />}
              onClick={() => setColumn("new")}
            >
              {t("fields.add")}
            </Button>
          )}
          {pages > 1 && (
            <Pagination
              className="self-center"
              size="sm"
              total={pages}
              value={page}
              onChange={setPage}
              getItemProps={(n) => ({ "aria-label": t("page", { page: n }) })}
            />
          )}
        </>
      )}
      <Filters
        table={table}
        viewing={viewing}
        labels={labels}
        opened={filtering}
        onClose={() => setFiltering(false)}
      />
      {column && (
        <FieldWindow table={table} field={column === "new" ? null : column} onClose={() => setColumn(null)} />
      )}
      {row && (
        <RowWindow
          table={table}
          id={row}
          onClose={() => go({ panel: "tables", table: table.id, view: from })}
        />
      )}
    </div>
  );
}

function Head({ table, view, viewing }: { table: TableDetail; view: View | undefined; viewing: Viewing }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const draftRequest = useUi((s) => s.draftRequest);
  const asks = useCan("ask");
  const update = useUpdateTable(table.id);
  const remove = useDeleteTable();
  const save = useExportTable(table.id);
  const pins = useTablePins();
  const pin = usePinTable(table.id);
  const pinned = !!pins.data?.some(
    (p) => p.table_id === table.id && (p.view_id ?? null) === (view?.id ?? null),
  );
  const notify = useNotify();
  const [editing, setEditing] = useState(false);
  const [importing, setImporting] = useState(false);
  const askDelete = async () => {
    const yes = await confirmAction({
      message: t("deleteTable.confirm", { name: table.name, count: table.rows }),
      confirmLabel: tc("common.delete"),
    });
    if (yes) remove.mutate(table.id, { onError: notify.error, onSuccess: () => go({ panel: "tables" }) });
  };
  return (
    <div className="flex items-start gap-3">
      <Tooltip label={t("all")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={36}
          aria-label={t("all")}
          onClick={() => go({ panel: "tables" })}
        >
          <IconArrowLeft size={18} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <TableMark table={table} />
      <div className="min-w-0 flex-1">
        <h3 className="m-0 truncate text-base font-semibold" dir="auto">
          {table.name}
        </h3>
        {table.description && (
          <p className="m-0 mt-0.5 text-xs text-muted [overflow-wrap:anywhere]" dir="auto">
            {table.description}
          </p>
        )}
      </div>
      {asks && (
        <Button
          size="xs"
          variant="light"
          className="max-sm:hidden"
          leftSection={<IconSparkles size={14} aria-hidden="true" />}
          onClick={() => draftRequest(t("askRequest", { name: table.name }))}
        >
          {t("ask")}
        </Button>
      )}
      <Menu position="bottom-end" withinPortal>
        <Tooltip label={t("more")}>
          <Menu.Target>
            <ActionIcon variant="default" size={30} aria-label={t("more")}>
              <IconDots size={16} aria-hidden="true" />
            </ActionIcon>
          </Menu.Target>
        </Tooltip>
        <Menu.Dropdown>
          {asks && (
            <Menu.Item
              className="sm:hidden"
              leftSection={<IconSparkles size={14} aria-hidden="true" />}
              onClick={() => draftRequest(t("askRequest", { name: table.name }))}
            >
              {t("ask")}
            </Menu.Item>
          )}
          {table.can_edit && (
            <Menu.Item
              leftSection={<IconPencil size={14} aria-hidden="true" />}
              onClick={() => setEditing(true)}
            >
              {t("edit")}
            </Menu.Item>
          )}
          {!table.archived_at && (
            <Menu.Item
              leftSection={
                pinned ? (
                  <IconPinnedOff size={14} aria-hidden="true" />
                ) : (
                  <IconPin size={14} aria-hidden="true" />
                )
              }
              onClick={() =>
                pin.mutate(
                  { view_id: view?.id ?? null, pinned: !pinned },
                  {
                    onError: notify.error,
                    onSuccess: () => notify.saved(t(pinned ? "pins.removed" : "pins.added")),
                  },
                )
              }
            >
              {pinned ? t("pins.remove") : view ? t("pins.addView", { name: view.name }) : t("pins.add")}
            </Menu.Item>
          )}
          {table.can_edit && !table.archived_at && (
            <Menu.Item
              leftSection={<IconFileImport size={14} aria-hidden="true" />}
              onClick={() => setImporting(true)}
            >
              {t("import.into")}
            </Menu.Item>
          )}
          <Menu.Item
            leftSection={<IconDownload size={14} aria-hidden="true" />}
            onClick={() =>
              save.mutate(askedBy(viewing.config, table.fields, ""), {
                onError: notify.error,
                onSuccess: (text) => download(`${table.name}.csv`, text as string, "text/csv"),
              })
            }
          >
            {t("export")}
          </Menu.Item>
          {table.can_edit && (
            <>
              <Menu.Item
                leftSection={
                  table.archived_at ? (
                    <IconArchiveOff size={14} aria-hidden="true" />
                  ) : (
                    <IconArchive size={14} aria-hidden="true" />
                  )
                }
                onClick={() => update.mutate({ archived: !table.archived_at }, { onError: notify.error })}
              >
                {table.archived_at ? t("unarchive") : t("archive")}
              </Menu.Item>
              <Menu.Divider />
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={14} aria-hidden="true" />}
                onClick={() => void askDelete()}
              >
                {t("deleteTable.action")}
              </Menu.Item>
            </>
          )}
        </Menu.Dropdown>
      </Menu>
      {editing && <TableForm table={table} onClose={() => setEditing(false)} />}
      {importing && <ImportWindow table={table} onClose={() => setImporting(false)} />}
    </div>
  );
}

/** Which columns are on screen. */
function Columns({ table, viewing }: { table: TableDetail; viewing: Viewing }) {
  const t = useTranslations("tables");
  const { hidden } = viewing.config;
  const gone = table.fields.filter((f) => hidden.includes(f.key)).length;
  return (
    <Menu closeOnItemClick={false} position="bottom-start" withinPortal>
      <Menu.Target>
        <Button
          size="xs"
          variant={gone > 0 ? "light" : "default"}
          leftSection={<IconColumns3 size={14} aria-hidden="true" />}
        >
          {gone > 0 ? t("hiddenColumns", { count: gone }) : t("columns")}
        </Button>
      </Menu.Target>
      <Menu.Dropdown mah={360} style={{ overflowY: "auto" }}>
        {table.fields.map((f) => {
          const on = !hidden.includes(f.key);
          const last = on && gone === table.fields.length - 1;
          return (
            <MenuCheck
              key={f.id}
              checked={on}
              disabled={last}
              data-reason-shown // In its description.
              onChange={() =>
                viewing.change({ hidden: on ? [...hidden, f.key] : hidden.filter((k) => k !== f.key) })
              }
            >
              <Checkbox
                size="xs"
                checked={on}
                readOnly
                tabIndex={-1}
                disabled={last}
                data-reason-shown
                label={f.name}
                description={last ? t("lastColumn") : undefined}
                styles={{ root: { pointerEvents: "none" } }}
              />
            </MenuCheck>
          );
        })}
      </Menu.Dropdown>
    </Menu>
  );
}

/** A row from the name alone; with every column when the table wants more than a name. */
function QuickAdd({ table }: { table: TableDetail }) {
  const t = useTranslations("tables");
  const save = useSaveRows(table.id);
  const notify = useNotify();
  const [name, setName] = useState("");
  const [start, setStart] = useState<Cells | null>(null);
  const title = titleField(table.fields);
  const quick = title?.kind === "text" && !table.fields.some((f) => f.required && f.id !== title.id);
  const cells: Cells = title?.kind === "text" && name.trim() ? { [title.key]: name.trim() } : {};
  return (
    <>
      <form
        className="flex flex-wrap items-end gap-2"
        data-guide="tables.add"
        aria-label={t("addRow")}
        onSubmit={(e) => {
          e.preventDefault();
          if (!quick) return setStart(cells);
          if (name.trim()) save.mutate([{ cells }], { onError: notify.error, onSuccess: () => setName("") });
        }}
      >
        {quick && (
          <>
            <TextInput
              className="min-w-[180px] flex-1"
              size="xs"
              label={t("addRow")}
              placeholder={title.name}
              maxLength={2000}
              value={name}
              onChange={(e) => setName(e.currentTarget.value)}
            />
            <SubmitButton
              size="xs"
              leftSection={<IconPlus size={14} aria-hidden="true" />}
              loading={save.isPending}
              disabled={!name.trim()}
              reason={t("missing", { fields: title.name })}
            >
              {t("add")}
            </SubmitButton>
          </>
        )}
        <Button
          size="xs"
          variant={quick ? "default" : "filled"}
          leftSection={quick ? undefined : <IconPlus size={14} aria-hidden="true" />}
          onClick={() => setStart(cells)}
        >
          {quick ? t("addWithAll") : t("addRow")}
        </Button>
      </form>
      {start && (
        <NewRow
          table={table}
          start={start}
          onClose={() => {
            setStart(null);
            setName("");
          }}
        />
      )}
    </>
  );
}

/** What can be done with the rows that are ticked. */
function Several({
  table,
  chosen,
  onOver,
}: {
  table: TableDetail;
  chosen: ReadonlySet<string>;
  onOver: () => void;
}) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const remove = useDeleteRows(table.id);
  const notify = useNotify();
  const [changing, setChanging] = useState(false);
  const count = chosen.size;
  const askDelete = async () => {
    const yes = await confirmAction({
      message: t("several.deleteConfirm", { count }),
      confirmLabel: tc("common.delete"),
    });
    if (yes) remove.mutate([...chosen], { onError: notify.error, onSuccess: onOver });
  };
  return (
    <div
      className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2"
      role="group"
      aria-label={t("several.count", { count })}
    >
      <span className="me-auto text-sm">{t("several.count", { count })}</span>
      <Button
        size="xs"
        variant="default"
        leftSection={<IconPencil size={14} aria-hidden="true" />}
        onClick={() => setChanging(true)}
      >
        {t("several.change")}
      </Button>
      <Button
        size="xs"
        variant="light"
        color="red"
        loading={remove.isPending}
        leftSection={<IconTrash size={14} aria-hidden="true" />}
        onClick={() => void askDelete()}
      >
        {tc("common.delete")}
      </Button>
      <Tooltip label={t("several.none")}>
        <ActionIcon variant="subtle" color="gray" aria-label={t("several.none")} onClick={onOver}>
          <IconX size={15} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      {changing && (
        <ChangeSeveral
          table={table}
          rows={[...chosen]}
          onClose={() => setChanging(false)}
          onDone={() => {
            setChanging(false);
            onOver();
          }}
        />
      )}
    </div>
  );
}

/** One column of several rows gets the same value. */
function ChangeSeveral({
  table,
  rows,
  onClose,
  onDone,
}: {
  table: TableDetail;
  rows: string[];
  onClose: () => void;
  onDone: () => void;
}) {
  const t = useTranslations("tables");
  const save = useSaveRows(table.id);
  const notify = useNotify();
  // A column that says the same in two rows only once cannot be given one value for all.
  const fields = table.fields.filter((f) => f.kind !== "formula" && !f.unique);
  const [key, setKey] = useState((fields.find((f) => f.kind === "choice") ?? fields[0])?.key ?? null);
  const [value, setValue] = useState<Cell>(null);
  const field = fields.find((f) => f.key === key);
  return (
    <FormModal opened onClose={onClose} title={t("several.changeTitle", { count: rows.length })} size="md">
      <form
        className="flex flex-col gap-4"
        aria-label={t("several.change")}
        onSubmit={(e) => {
          e.preventDefault();
          if (!field) return;
          save.mutate(
            rows.map((id) => ({ id, cells: { [field.key]: value === "" ? null : (value ?? null) } })),
            {
              onError: notify.error,
              onSuccess: () => {
                notify.saved();
                onDone();
              },
            },
          );
        }}
      >
        <Select
          label={t("filter.field")}
          allowDeselect={false}
          value={key}
          data={fields.map((f) => ({ value: f.key, label: f.name }))}
          onChange={(v) => {
            setKey(v);
            setValue(null);
          }}
        />
        {field && (
          <CellEditor
            key={field.id}
            field={field}
            label={t("several.value")}
            value={value}
            labels={{}}
            workspaceId={table.workspace_id}
            onChange={setValue}
          />
        )}
        <p className="m-0 text-xs text-muted">{t("several.emptyInfo")}</p>
        <FormActions onCancel={onClose}>
          <SubmitButton disabled={!field} loading={save.isPending}>
            {t("several.change")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}

/** The rows on a phone: one card each, with the first columns that say something. */
function Cards({
  table,
  fields,
  lots,
  labels,
  onOpen,
}: {
  table: TableDetail;
  fields: Field[];
  lots: Lot[];
  labels: Labels;
  onOpen: (row: string) => void;
}) {
  const t = useTranslations("tables");
  const words = useWords();
  const name = titleField(table.fields);
  return (
    <div className="flex flex-col gap-4">
      {lots.map((lot) => (
        <section key={lot.key} className="flex flex-col gap-2">
          {lot.name !== null && (
            <h4 className="m-0 text-xs font-semibold" dir="auto">
              {lot.name || t("without")}
              {lot.count !== null && <span className="ms-2 font-normal text-muted">{lot.count}</span>}
            </h4>
          )}
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {lot.rows.map((row) => {
              const says = fields.filter((f) => {
                const v = row.cells[f.key];
                return f.id !== name?.id && v !== null && v !== undefined && v !== "" && v !== false;
              });
              return (
                <li key={row.id}>
                  <button
                    type="button"
                    data-testid="table-row"
                    className="flex w-full cursor-pointer flex-col gap-1.5 rounded-xl border border-line bg-bg px-3 py-2.5 text-start"
                    onClick={() => onOpen(row.id)}
                  >
                    <span className="w-full truncate text-sm font-medium" dir="auto">
                      {(name && words(name, row.cells[name.key], labels)) || t("untitled")}
                    </span>
                    {says.slice(0, 4).map((f) => (
                      <span key={f.id} className="flex w-full items-baseline gap-2 text-xs">
                        <span className="w-[38%] shrink-0 truncate text-muted" dir="auto">
                          {f.name}
                        </span>
                        <span className="min-w-0 flex-1 truncate">
                          <CellView field={f} value={row.cells[f.key]} labels={labels} links={false} />
                        </span>
                      </span>
                    ))}
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </div>
  );
}
