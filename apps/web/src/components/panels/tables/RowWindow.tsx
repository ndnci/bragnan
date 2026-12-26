"use client";

import { Button, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChecklist, IconRobot, IconTableShortcut, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent, type ReactNode } from "react";
import { useCreateTask } from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import {
  cellsOf,
  titleField,
  useAddField,
  useDeleteRows,
  useRow,
  useSaveRows,
  type Cell,
  type Cells,
  type Field,
  type Labels,
  type RowDetail,
  type RowEvent,
  type TableDetail,
} from "@/lib/tables";
import { useTimeZone } from "@/lib/zoned";
import { SubmitButton } from "../../Explain";
import { FormModal } from "../../FormModal";
import { Empty, ListSkeleton, useNotify } from "../ui";
import { CellEditor } from "./CellEditor";
import { useWords } from "./CellView";

const same = (a: Cell, b: Cell) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** Every column of a row, one under the other. What is empty is sent as nothing. */
function Fields({
  table,
  cells,
  labels,
  errors,
  onChange,
}: {
  table: TableDetail;
  cells: Cells;
  labels: Labels;
  errors: Record<string, string>;
  onChange: (key: string, value: Cell) => void;
}) {
  return (
    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
      {table.fields.map((f, i) => (
        <div key={f.id} className={f.kind === "long_text" ? "sm:col-span-2" : "min-w-0"}>
          <CellEditor
            field={f}
            label={
              <>
                {f.name}
                {f.required && <span className="ms-0.5 text-[var(--mantine-color-red-6)]">*</span>}
              </>
            }
            value={cells[f.key]}
            labels={labels}
            workspaceId={table.workspace_id}
            error={errors[f.key]}
            disabled={!table.can_edit}
            data-reason-shown // Said above the columns.
            autoFocus={i === 0 && !cells[f.key]}
            onChange={(v) => onChange(f.key, v === "" ? null : v)}
          />
        </div>
      ))}
    </div>
  );
}

/** What a row still misses before it can be kept. */
const missing = (table: TableDetail, cells: Cells) =>
  table.fields.filter((f) => f.required && (cells[f.key] === undefined || cells[f.key] === null));

/** A new row, with all its columns. */
export function NewRow({ table, start, onClose }: { table: TableDetail; start: Cells; onClose: () => void }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const save = useSaveRows(table.id);
  const notify = useNotify();
  const [cells, setCells] = useState<Cells>(start);
  const lacks = missing(table, cells);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate([{ cells }], {
      onSuccess: () => {
        notify.saved(t("rowAdded"));
        onClose();
      },
    });
  };
  const errors = fieldErrors(save.error, tc);
  const about = table.fields.some((f) => errors[f.key]);
  return (
    <FormModal opened onClose={onClose} title={t("addRow")} size="xl">
      <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("addRow")}>
        <Fields
          table={table}
          cells={cells}
          labels={{}}
          errors={errors}
          onChange={(key, value) => setCells((c) => ({ ...c, [key]: value }))}
        />
        {save.isError && !about && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("common.cancel")}
          </Button>
          <SubmitButton
            loading={save.isPending}
            disabled={lacks.length > 0 || Object.values(cells).every((c) => c === null || c === undefined)}
            reason={
              lacks.length > 0 ? t("missing", { fields: lacks.map((f) => f.name).join(", ") }) : t("allEmpty")
            }
          >
            {t("add")}
          </SubmitButton>
        </div>
      </form>
    </FormModal>
  );
}

/** A row that is open: its columns, the rows that name it, what can be done with it and what happened to it. */
export function RowWindow({ table, id, onClose }: { table: TableDetail; id: string; onClose: () => void }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const words = useWords();
  const row = useRow(table.id, id);
  const name = titleField(table.fields);
  const title =
    (row.data && name && words(name, cellsOf(row.data.row).cells[name.key], row.data.labels)) ||
    t("untitled");
  return (
    <FormModal opened onClose={onClose} title={<span dir="auto">{title}</span>} size="xl">
      {row.data ? (
        <Open key={id} table={table} detail={row.data} title={title} onClose={onClose} />
      ) : row.isError ? (
        <Alert color="red">{errorMessage(row.error, tc)}</Alert>
      ) : (
        <ListSkeleton />
      )}
    </FormModal>
  );
}

function Open({
  table,
  detail,
  title,
  onClose,
}: {
  table: TableDetail;
  detail: RowDetail;
  title: string;
  onClose: () => void;
}) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const save = useSaveRows(table.id);
  const remove = useDeleteRows(table.id);
  const notify = useNotify();
  const cells = cellsOf(detail.row).cells;
  const [draft, setDraft] = useState<Cells>({});
  const now = { ...cells, ...draft };
  const changed = Object.fromEntries(Object.entries(draft).filter(([key, v]) => !same(v, cells[key])));
  const lacks = missing(table, now);
  const errors = fieldErrors(save.error, tc);
  const about = table.fields.some((f) => errors[f.key]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate([{ id: detail.row.id, cells: changed }], {
      onSuccess: () => {
        notify.saved();
        setDraft({});
      },
    });
  };
  const askDelete = async () => {
    const yes = await confirmAction({
      message: t("deleteRow.confirm", { name: title }),
      confirmLabel: tc("common.delete"),
    });
    if (yes) remove.mutate([detail.row.id], { onError: notify.error, onSuccess: onClose });
  };
  const nothing = Object.keys(changed).length === 0;

  return (
    <div className="flex flex-col gap-6">
      {!table.can_edit && <Alert color="gray">{t("readOnly")}</Alert>}
      <form className="flex flex-col gap-4" onSubmit={submit} aria-label={title}>
        <Fields
          table={table}
          cells={now}
          labels={detail.labels}
          errors={errors}
          onChange={(key, value) => setDraft((d) => ({ ...d, [key]: value }))}
        />
        {save.isError && !about && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
        {table.can_edit && (
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Button
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={15} aria-hidden="true" />}
              loading={remove.isPending}
              onClick={() => void askDelete()}
            >
              {t("deleteRow.action")}
            </Button>
            <div className="flex flex-wrap gap-2">
              <MakeTask table={table} detail={detail} title={title} />
              <SubmitButton
                loading={save.isPending}
                disabled={nothing || lacks.length > 0}
                reason={
                  nothing
                    ? tc("common.nothingChanged")
                    : t("missing", { fields: lacks.map((f) => f.name).join(", ") })
                }
              >
                {tc("common.save")}
              </SubmitButton>
            </div>
          </div>
        )}
      </form>
      {detail.named_by.length > 0 && (
        <Section title={t("namedBy")}>
          <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
            {detail.named_by.map((r) => (
              <li key={`${r.row_id}/${r.field_name}`}>
                <UnstyledButton
                  className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-sm hover:bg-surface"
                  onClick={() => go({ panel: "tables", table: r.table_id, row: r.row_id })}
                >
                  <IconTableShortcut size={15} className="shrink-0 text-muted" aria-hidden="true" />
                  <span className="min-w-0 truncate" dir="auto">
                    {r.title || t("untitled")}
                  </span>
                  <span className="shrink-0 text-xs text-muted" dir="auto">
                    {t("namedIn", { table: r.table_name, field: r.field_name })}
                  </span>
                </UnstyledButton>
              </li>
            ))}
          </ul>
        </Section>
      )}
      <Section title={t("history.title")}>
        <History fields={table.fields} events={detail.events} labels={detail.labels} />
      </Section>
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className="m-0 text-[13px] font-semibold">{title}</h3>
      {children}
    </section>
  );
}

/** A task about this row, linked to it: in its column of tasks, made if there is none. */
function MakeTask({ table, detail, title }: { table: TableDetail; detail: RowDetail; title: string }) {
  const t = useTranslations("tables");
  const create = useCreateTask();
  const add = useAddField(table.id);
  const save = useSaveRows(table.id);
  const notify = useNotify();
  const cells = cellsOf(detail.row).cells;
  const column = table.fields.find((f) => f.kind === "task");

  const make = async () => {
    if (!column) {
      const yes = await confirmAction({
        title: t("task.make"),
        message: t("task.needsColumn"),
        confirmLabel: t("task.make"),
        danger: false,
      });
      if (!yes) return;
    }
    try {
      const into = column ?? (await add.mutateAsync({ name: t("task.column"), kind: "task" }));
      const task = await create.mutateAsync({ title, workspace_id: table.workspace_id });
      const before = cells[into.key];
      await save.mutateAsync([
        { id: detail.row.id, cells: { [into.key]: [...(Array.isArray(before) ? before : []), task.id] } },
      ]);
      notify.saved(t("task.made"));
    } catch (e) {
      notify.error(e);
    }
  };
  return (
    <Button
      variant="default"
      leftSection={<IconChecklist size={15} aria-hidden="true" />}
      loading={create.isPending || add.isPending || save.isPending}
      onClick={() => void make()}
    >
      {t("task.make")}
    </Button>
  );
}

/** Who changed what, the newest first: the person, or the assistant for them. */
function History({ fields, events, labels }: { fields: Field[]; events: RowEvent[]; labels: Labels }) {
  const t = useTranslations("tables");
  const format = useFormatter();
  const tz = useTimeZone();
  const words = useWords();
  const go = useUi((s) => s.go);
  if (events.length === 0) return <Empty>{t("history.none")}</Empty>;
  return (
    <ol className="m-0 flex list-none flex-col gap-3 p-0">
      {events.map((e) => {
        const changes = Object.entries(e.data as Record<string, [Cell, Cell]>).flatMap(([key, change]) => {
          const field = fields.find((f) => f.key === key);
          return field && Array.isArray(change) ? [{ field, before: change[0], after: change[1] }] : [];
        });
        const who = e.actor_name ?? t("history.someone");
        return (
          <li key={e.id} className="flex flex-col gap-1 text-xs text-muted">
            <span className="flex flex-wrap items-center gap-x-2">
              {e.by_agent && <IconRobot size={14} aria-hidden="true" />}
              <span className="text-ink">
                {t(
                  `history.${e.kind === "created" ? "created" : "changed"}.${e.by_agent ? "agent" : "person"}`,
                  {
                    who,
                  },
                )}
              </span>
              <time dateTime={e.created_at}>
                {format.dateTime(new Date(e.created_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: tz,
                })}
              </time>
              {e.run_id && (
                <button
                  type="button"
                  className="cursor-pointer border-0 bg-transparent p-0 text-accent underline-offset-2 hover:underline"
                  onClick={() => go({ panel: "activity", run: e.run_id! })}
                >
                  {t("history.request")}
                </button>
              )}
            </span>
            {e.kind !== "created" && changes.length > 0 && (
              <ul className="m-0 flex list-none flex-col gap-0.5 p-0 ps-3">
                {changes.map(({ field, before, after }) => (
                  <li key={field.id} dir="auto" className="[overflow-wrap:anywhere]">
                    {t("history.change", {
                      field: field.name,
                      before: words(field, before, labels) || t("nothing"),
                      after: words(field, after, labels) || t("nothing"),
                    })}
                  </li>
                ))}
              </ul>
            )}
          </li>
        );
      })}
    </ol>
  );
}
