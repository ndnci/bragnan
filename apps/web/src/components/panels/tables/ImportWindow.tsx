"use client";

import { Button, Checkbox, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconFileSpreadsheet, IconUpload } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import {
  IMPORTED_KINDS,
  MOST_FIELDS,
  startingPlan,
  useReadTableFile,
  useStartImport,
  type FieldKind,
  type FileSheet,
  type Planned,
  type TableDetail,
  type TableFile,
} from "@/lib/tables";
import { pickWorkspace, useChosenWorkspace } from "@/lib/workspaces";
import { GiveFile } from "../../files/ChooseFile";
import { CurrencySelect } from "../../CurrencySelect";
import { SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { useWorkspaceLabel } from "../../WorkspaceIcon";
import { canBeUnique, KIND_GROUPS, KIND_ICONS } from "./kinds";

const ACCEPT = ".csv,.tsv,.txt,.xlsx,.xlsm,.zip,text/csv";
/** A column of the file that is made, not put in one the table has. */
const NEW = "";

/** A file that becomes a table, or the rows of the one that is open. Nothing is made before the last button. */
export function ImportWindow({ table, onClose }: { table?: TableDetail; onClose: () => void }) {
  const t = useTranslations("tables.import");
  const read = useReadTableFile();
  return (
    <FormModal
      opened
      onClose={onClose}
      title={table ? t("intoTitle", { name: table.name }) : t("title")}
      size="xl"
    >
      {read.data ? (
        <Decide
          key={read.data.id}
          file={read.data}
          table={table}
          onClose={onClose}
          onOther={() => read.reset()}
        />
      ) : (
        <Choose read={read} />
      )}
    </FormModal>
  );
}

function Choose({ read }: { read: ReturnType<typeof useReadTableFile> }) {
  const t = useTranslations("tables.import");
  const tc = useTranslations();
  const [over, setOver] = useState(false);
  const errors = fieldErrors(read.error, tc);
  const give = (file: File | null | undefined) => {
    if (file && !read.isPending) read.mutate(file);
  };
  return (
    <div className="flex flex-col gap-4">
      <div
        className={`flex flex-col items-center gap-3 rounded-2xl border border-dashed px-6 py-10 text-center ${over ? "border-accent bg-surface" : "border-line"}`}
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          give(e.dataTransfer.files[0]);
        }}
      >
        <IconFileSpreadsheet size={36} stroke={1.3} className="text-accent" aria-hidden="true" />
        <p className="m-0 text-sm">{t("drop")}</p>
        <GiveFile accept={ACCEPT} onChange={give}>
          {(props) => (
            <Button
              {...props}
              loading={read.isPending}
              leftSection={<IconUpload size={15} aria-hidden="true" />}
            >
              {t("choose")}
            </Button>
          )}
        </GiveFile>
        <p className="m-0 text-xs text-muted">{t("formats")}</p>
      </div>
      {read.isError && <Alert color="red">{errors.file ?? errorMessage(read.error, tc)}</Alert>}
      <div className="flex flex-col gap-1 text-xs text-muted">
        <b className="font-medium text-ink">{t("whereTitle")}</b>
        {(["notion", "airtable", "sheets", "excel"] as const).map((from) => (
          <p key={from} className="m-0">
            {t.rich(`where.${from}`, { b: (chunks) => <b className="font-medium text-ink">{chunks}</b> })}
          </p>
        ))}
      </div>
    </div>
  );
}

function Decide({
  file,
  table,
  onClose,
  onOther,
}: {
  file: TableFile;
  table?: TableDetail;
  onClose: () => void;
  onOther: () => void;
}) {
  const t = useTranslations("tables.import");
  const tt = useTranslations("tables");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const me = useMe().data;
  const label = useWorkspaceLabel();
  const chosen = useChosenWorkspace();
  const start = useStartImport();
  const spaces = me?.workspaces ?? [];
  const [space, setSpace] = useState(() => pickWorkspace(spaces, chosen)?.id ?? null);
  const [at, setAt] = useState(0);
  const sheet = file.sheets[at]!;
  const [name, setName] = useState(sheet.name);
  const [plan, setPlan] = useState<Planned[]>(() => startingPlan(sheet, table?.fields));
  const [by, setBy] = useState<string | null>(null);
  const errors = fieldErrors(start.error, tc);

  const open = (n: number) => {
    const next = file.sheets[n];
    if (!next) return;
    setAt(n);
    setName(next.name);
    setPlan(startingPlan(next, table?.fields));
    setBy(null);
    start.reset();
  };
  const change = (from: number, part: Partial<Planned>) =>
    setPlan((all) => all.map((c) => (c.from === from ? { ...c, ...part } : c)));

  const taken = plan.filter((c) => c.take);
  const room = MOST_FIELDS - (table?.fields.length ?? 0);
  const made = taken.filter((c) => c.into === NEW).length;
  const kindOf = (c: Planned): FieldKind =>
    c.into === NEW ? c.kind : (table?.fields.find((f) => f.key === c.into)?.kind ?? "text");
  const apart = taken.filter((c) => canBeUnique(kindOf(c)));
  const tooMany = made > room;
  // What the server says of a column, by its place among those that are taken.
  const wrong = (c: Planned) => {
    const n = taken.indexOf(c);
    const of = Object.entries(errors).find(([field]) => field.startsWith(`columns.${n}.`));
    return n >= 0 ? of?.[1] : undefined;
  };
  const elsewhere =
    start.error instanceof ApiError &&
    start.error.fields.length > 0 &&
    start.error.fields.every((f) => /^columns\.\d+\./.test(f.field) || f.field === "name");

  const submit = (e: FormEvent) => {
    e.preventDefault();
    start.mutate(
      {
        id: file.id,
        plan: {
          sheet: at,
          table_id: table?.id ?? null,
          name: table ? null : name.trim(),
          workspace_id: table ? null : space,
          unique_by: by === null ? null : Number(by),
          columns: taken.map((c) => ({
            from: c.from,
            day_order: c.dayOrder,
            ...(c.into === NEW
              ? { name: c.name.trim(), kind: c.kind, options: optionsOf(c) }
              : { into: c.into }),
          })),
        },
      },
      {
        onSuccess: (started) => {
          onClose();
          if (started.table_id) go({ panel: "tables", table: started.table_id });
        },
      },
    );
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("title")}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="m-0 min-w-0 truncate text-sm">
          <b className="font-medium">{file.file_name}</b>{" "}
          <span className="text-muted">{tt("rows", { count: sheet.rows })}</span>
        </p>
        <Button size="compact-sm" variant="default" onClick={onOther}>
          {t("other")}
        </Button>
      </div>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {file.sheets.length > 1 && (
          <Select
            label={t("sheet")}
            allowDeselect={false}
            value={String(at)}
            data={file.sheets.map((s, i) => ({
              value: String(i),
              label: s.name || t("sheetNumber", { number: i + 1 }),
              hint: tt("rows", { count: s.rows }),
            }))}
            onChange={(v) => open(Number(v))}
          />
        )}
        {!table && (
          <TextInput
            label={tt("name")}
            required
            maxLength={120}
            value={name}
            error={errors.name}
            onChange={(e) => setName(e.currentTarget.value)}
          />
        )}
        {!table && spaces.length > 1 && (
          <Select
            label={tt("new.space")}
            description={tt("new.spaceAbout")}
            inputWrapperOrder={["label", "input", "description", "error"]}
            allowDeselect={false}
            value={space}
            onChange={setSpace}
            data={spaces.map((w) => ({ value: w.id, label: label(w) }))}
          />
        )}
        <Select
          label={t("twice")}
          description={by === null ? t("twiceAll") : t("twiceBy")}
          inputWrapperOrder={["label", "input", "description", "error"]}
          allowDeselect={false}
          value={by ?? "all"}
          error={errors.unique_by}
          data={[
            { value: "all", label: t("addAll") },
            ...apart.map((c) => ({ value: String(c.from), label: t("compare", { column: c.name }) })),
          ]}
          onChange={(v) => setBy(v === "all" ? null : v)}
        />
      </div>
      <fieldset className="m-0 flex min-w-0 flex-col gap-2 border-0 p-0">
        <legend className="mb-2 p-0 text-sm font-medium">{t("columns")}</legend>
        <p className="m-0 text-xs text-muted">{t("columnsAbout")}</p>
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {plan.map((c) => (
            <Column
              key={c.from}
              column={c}
              found={sheet.columns[c.from]!}
              table={table}
              error={wrong(c)}
              onChange={(part) => change(c.from, part)}
            />
          ))}
        </ul>
      </fieldset>
      {tooMany && <Alert color="orange">{t("tooManyColumns", { count: room })}</Alert>}
      {start.isError && !elsewhere && (
        <Alert color="red">{errors.sheet ?? Object.values(errors)[0] ?? errorMessage(start.error, tc)}</Alert>
      )}
      <FormActions onCancel={onClose}>
        <SubmitButton
          loading={start.isPending}
          disabled={taken.length === 0 || tooMany || (!table && !name.trim())}
        >
          {t("start", { count: sheet.rows })}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** What was read in the values goes with the kind that was read; an amount always has its currency. */
const optionsOf = (c: Planned) => ({
  ...(c.kind === c.guessed && c.options),
  ...(c.kind === "money" && { currency: c.options.currency ?? "EUR" }),
});

function Column({
  column: c,
  found,
  table,
  error,
  onChange,
}: {
  column: Planned;
  found: FileSheet["columns"][number];
  table?: TableDetail;
  error?: string;
  onChange: (part: Partial<Planned>) => void;
}) {
  const t = useTranslations("tables.import");
  const tt = useTranslations("tables");
  const into = table?.fields.find((f) => f.key === c.into);
  const kind = into?.kind ?? c.kind;
  const days = kind === "date" || kind === "date_time";
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line p-3">
      <Checkbox
        size="xs"
        color="accent"
        checked={c.take}
        onChange={(e) => onChange({ take: e.currentTarget.checked })}
        label={<b className="font-medium">{found.name}</b>}
        description={
          found.samples.length > 0
            ? t("samples", {
                values: found.samples.map((s) => s.replace(/\s+/g, " ").slice(0, 40)).join(" · "),
              })
            : t("noValue")
        }
      />
      {c.take && (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {table && (
            <Select
              size="xs"
              label={t("into")}
              allowDeselect={false}
              value={c.into || "new"}
              error={error}
              data={[
                { value: "new", label: t("newColumn") },
                ...table.fields
                  .filter((f) => IMPORTED_KINDS.includes(f.kind))
                  .map((f) => {
                    const Icon = KIND_ICONS[f.kind];
                    return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
                  }),
              ]}
              onChange={(v) => onChange({ into: !v || v === "new" ? NEW : v })}
            />
          )}
          {!into && (
            <>
              <TextInput
                size="xs"
                label={tt("fields.name")}
                maxLength={80}
                value={c.name}
                error={table ? undefined : error}
                onChange={(e) => onChange({ name: e.currentTarget.value })}
              />
              <Select
                size="xs"
                label={tt("fields.kind")}
                allowDeselect={false}
                value={c.kind}
                data={Object.entries(KIND_GROUPS)
                  .map(([group, kinds]) => ({
                    group: tt(`kindGroups.${group as keyof typeof KIND_GROUPS}`),
                    items: kinds
                      .filter((k) => IMPORTED_KINDS.includes(k))
                      .map((k) => {
                        const Icon = KIND_ICONS[k];
                        return {
                          value: k,
                          label: tt(`kinds.${k}.name`),
                          hint: tt(`kinds.${k}.about`),
                          icon: <Icon size={15} stroke={1.7} aria-hidden="true" />,
                        };
                      }),
                  }))
                  .filter((g) => g.items.length > 0)}
                onChange={(v) => v && onChange({ kind: v as FieldKind })}
              />
              {c.kind === "money" && (
                <CurrencySelect
                  size="xs"
                  label={tt("fields.currency")}
                  value={c.options.currency ?? "EUR"}
                  onChange={(currency) => onChange({ options: { ...c.options, currency } })}
                />
              )}
            </>
          )}
          {days && (found.day_order || kind !== c.guessed) && (
            <Select
              size="xs"
              label={t("dayOrder")}
              description={t("dayOrderAbout")}
              inputWrapperOrder={["label", "input", "description", "error"]}
              allowDeselect={false}
              value={c.dayOrder ?? "day_first"}
              data={(["day_first", "month_first"] as const).map((v) => ({
                value: v,
                label: t(`orders.${v}`),
              }))}
              onChange={(v) => onChange({ dayOrder: v === "month_first" ? "month_first" : "day_first" })}
            />
          )}
        </div>
      )}
    </li>
  );
}
