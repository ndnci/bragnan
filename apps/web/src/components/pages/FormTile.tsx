"use client";

import { TextInput } from "@mantine/core";
import { IconCircleCheck, IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState, type FormEvent } from "react";
import { BUTTON_WORDS, type TileConfig } from "@bragnan/client/pages";
import { askedFields, fillable, isBlank, lacking } from "@bragnan/client/tableForm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSaveRows, useTable, type Cells, type TableDetail } from "@/lib/tables";
import { Alert } from "../Alert";
import { SubmitButton } from "../Explain";
import { Notice } from "../Notice";
import { CellEditor } from "../panels/tables/CellEditor";
import { KIND_ICONS } from "../panels/tables/kinds";
import { MultiSelect } from "../Select";
import { TableFields } from "./fields";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** The columns of a table to fill in: a press adds the row, without opening the table. */
export function FormTile({ id, config }: { id: string; config: TileConfig }) {
  const table = useTable(id);
  if (table.isError && !table.data) return <Failed error={table.error} />;
  if (!table.data) return <TileSkeleton kind="form" />;
  return <Asked table={table.data} config={config} />;
}

function Asked({ table, config }: { table: TableDetail; config: TileConfig }) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const save = useSaveRows(table.id);
  const [cells, setCells] = useState<Cells>({});
  /** How many rows were added: the fields begin again, and what was done is said. */
  const [added, setAdded] = useState(0);
  const fields = askedFields(table.fields, config.fields);
  const lacks = lacking(fields, cells);
  const blank = isBlank(cells);
  const errors = fieldErrors(save.error, tc);
  const about = fields.some((f) => errors[f.key]);
  const closed = !table.can_edit || !!table.archived_at;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (closed || blank || lacks.length > 0 || save.isPending) return;
    save.mutate([{ cells }], {
      onSuccess: () => {
        setCells({});
        setAdded((n) => n + 1);
      },
    });
  };
  if (closed) return <Notice>{t(table.archived_at ? "archivedInfo" : "readOnly")}</Notice>;
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={table.name}>
      <div key={added} className="flex flex-col gap-3">
        {fields.map((f) => (
          <CellEditor
            key={f.id}
            field={f}
            label={
              <span dir="auto">
                {f.name}
                {f.required && <span className="ms-0.5 text-[var(--mantine-color-red-6)]">*</span>}
              </span>
            }
            value={cells[f.key]}
            labels={{}}
            workspaceId={table.workspace_id}
            error={errors[f.key]}
            onChange={(v) => setCells((c) => ({ ...c, [f.key]: v === "" ? null : v }))}
          />
        ))}
      </div>
      {save.isError && !about && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p role="status" className="m-0 flex items-center gap-1.5 text-[13px] text-muted">
          {added > 0 && blank && (
            <>
              <IconCircleCheck size={17} className="shrink-0 text-accent" aria-hidden="true" />
              {t("rowAdded")}
            </>
          )}
        </p>
        <SubmitButton
          leftSection={<IconPlus size={16} aria-hidden="true" />}
          loading={save.isPending}
          disabled={blank || lacks.length > 0}
          reason={blank ? t("allEmpty") : t("missing", { fields: lacks.map((f) => f.name).join(", ") })}
        >
          {config.button || t("add")}
        </SubmitButton>
      </div>
    </form>
  );
}

/** The table a form adds to, the columns it asks for, and the words of its button. */
export function FormFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  const tt = useTranslations("tables");
  const fields = fillable(useTable(config.table_id).data?.fields ?? []);
  return (
    <>
      <TableFields
        writes
        config={config}
        errors={errors}
        onChange={({ table_id }) => onChange({ ...(table_id && { table_id }), button: config.button })}
      />
      {fields.length > 0 && (
        <MultiSelect
          label={t("formFields")}
          description={t("formFieldsAbout")}
          placeholder={config.fields?.length ? undefined : t("formAll")}
          value={(config.fields ?? []).filter((key) => fields.some((f) => f.key === key))}
          error={errors.fields}
          data={fields.map((f) => ({
            value: f.key,
            label: f.name,
            hint: f.required ? t("formNeeded") : undefined,
            icon: createElement(KIND_ICONS[f.kind], { size: 15, "aria-hidden": true }),
          }))}
          onChange={(keys) => onChange({ ...config, fields: keys.length ? keys : undefined })}
        />
      )}
      <TextInput
        label={t("formButton")}
        placeholder={tt("add")}
        maxLength={BUTTON_WORDS}
        value={config.button ?? ""}
        error={errors.button}
        onChange={(e) => onChange({ ...config, button: e.currentTarget.value || undefined })}
      />
    </>
  );
}
