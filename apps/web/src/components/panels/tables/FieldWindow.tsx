"use client";

import { ActionIcon, Button, Switch, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlus, IconX } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors, saidHere } from "@/lib/errors";
import {
  useAddField,
  useTables,
  useUpdateField,
  type Choice,
  type Field,
  type FieldKind,
  type FieldOptions,
  type FieldRequest,
  type TableDetail,
} from "@/lib/tables";
import { CurrencySelect } from "../../CurrencySelect";
import { DisabledReason, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { ColorSelect } from "../tasks/ListsManager";
import { COLORS } from "../tasks/meta";
import { useNotify } from "../ui";
import { canBeUnique, isNumber, KIND_GROUPS, KIND_ICONS } from "./kinds";

/** The kinds of columns with what each is for, in groups. */
export function KindSelect({ value, onChange }: { value: FieldKind; onChange: (kind: FieldKind) => void }) {
  const t = useTranslations("tables");
  return (
    <Select
      label={t("fields.kind")}
      required
      allowDeselect={false}
      value={value}
      onChange={(v) => v && onChange(v as FieldKind)}
      data={Object.entries(KIND_GROUPS).map(([group, kinds]) => ({
        group: t(`kindGroups.${group as keyof typeof KIND_GROUPS}`),
        items: kinds.map((kind) => {
          const Icon = KIND_ICONS[kind];
          return {
            value: kind,
            label: t(`kinds.${kind}.name`),
            hint: t(`kinds.${kind}.about`),
            icon: <Icon size={15} stroke={1.7} aria-hidden="true" />,
          };
        }),
      }))}
    />
  );
}

/** A column to add (`field` is null) or to change: its name, its kind and what the kind needs. */
export function FieldWindow({
  table,
  field,
  onClose,
}: {
  table: TableDetail;
  field: Field | null;
  onClose: () => void;
}) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const add = useAddField(table.id);
  const update = useUpdateField(table.id);
  const notify = useNotify();
  const [name, setName] = useState(field?.name ?? "");
  const [kind, setKind] = useState<FieldKind>(field?.kind ?? "text");
  const [options, setOptions] = useState<FieldOptions>(field?.options ?? {});
  const [required, setRequired] = useState(field?.required ?? false);
  const [unique, setUnique] = useState(field?.unique ?? false);
  const error = field ? update.error : add.error;
  const errors = fieldErrors(error, tc);
  const set = (part: Partial<FieldOptions>) => setOptions((o) => ({ ...o, ...part }));

  const save = async (accept: boolean) => {
    const body: FieldRequest = {
      name: name.trim(),
      kind,
      options: { ...options, choices: options.choices?.filter((c) => c.name.trim()) },
      required: kind === "formula" ? false : required,
      unique: canBeUnique(kind) && unique,
      accept_loss: accept,
    };
    try {
      if (field) await update.mutateAsync({ field: field.id, ...body });
      else await add.mutateAsync(body);
      notify.saved();
      onClose();
    } catch (e) {
      // Some values cannot follow the new kind: they are lost only when the person says so.
      if (!(e instanceof ApiError && e.fields.some((f) => f.code === "would_empty"))) return;
      saidHere(e);
      const yes = await confirmAction({
        message: t("fields.wouldEmpty", { name: field?.name ?? name }),
        confirmLabel: t("fields.emptyThem"),
      });
      if (yes) await save(true);
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    void save(false);
  };
  const lacks =
    !name.trim() || (kind === "row" && !options.table_id) || (kind === "formula" && !options.formula?.trim());
  const shown = ["name", "formula", "unit", "table_id", "choices", "unique"];
  const asked = error instanceof ApiError && error.fields.some((f) => f.code === "would_empty");

  return (
    <FormModal opened onClose={onClose} title={field ? t("fields.edit") : t("fields.add")} size="md">
      <form className="flex flex-col gap-4" onSubmit={submit} aria-label={t("fields.edit")}>
        <TextInput
          data-autofocus
          label={t("fields.name")}
          required
          maxLength={80}
          value={name}
          error={errors.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <KindSelect value={kind} onChange={setKind} />
        {(kind === "choice" || kind === "tags") && (
          <Choices
            choices={options.choices ?? []}
            error={errors.choices}
            onChange={(choices) => set({ choices })}
          />
        )}
        {kind === "money" && (
          <CurrencySelect
            label={t("fields.currency")}
            value={options.currency ?? "EUR"}
            onChange={(currency) => set({ currency })}
          />
        )}
        {kind === "row" && (
          <OtherTable value={options.table_id ?? null} onChange={(table_id) => set({ table_id })} />
        )}
        {kind === "formula" && (
          <Formula
            table={table}
            field={field}
            value={options.formula ?? ""}
            error={errors.formula}
            onChange={(formula) => set({ formula })}
          />
        )}
        {isNumber(kind) && (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Select
              label={t("fields.decimals")}
              value={typeof options.decimals === "number" ? String(options.decimals) : "auto"}
              allowDeselect={false}
              data={[
                { value: "auto", label: t("fields.decimalsAuto") },
                ...[0, 1, 2, 3, 4].map((n) => ({ value: String(n), label: String(n) })),
              ]}
              onChange={(v) => set({ decimals: !v || v === "auto" ? null : Number(v) })}
            />
            {kind !== "money" && (
              <TextInput
                label={t("fields.unit")}
                placeholder={t("fields.unitExample")}
                maxLength={20}
                value={options.unit ?? ""}
                error={errors.unit}
                onChange={(e) => set({ unit: e.currentTarget.value })}
              />
            )}
          </div>
        )}
        {kind !== "formula" && (
          <Switch
            color="accent"
            label={t("fields.required")}
            description={t("fields.requiredAbout")}
            checked={required}
            onChange={(e) => setRequired(e.currentTarget.checked)}
          />
        )}
        <DisabledReason className="block" reason={canBeUnique(kind) ? null : t("fields.uniqueNot")}>
          <Switch
            color="accent"
            label={t("fields.unique")}
            description={t("fields.uniqueAbout")}
            disabled={!canBeUnique(kind)}
            checked={canBeUnique(kind) && unique}
            error={errors.unique}
            onChange={(e) => setUnique(e.currentTarget.checked)}
          />
        </DisabledReason>
        {error && !asked && !shown.some((f) => errors[f]) && (
          <Alert color="red">{Object.values(errors)[0] ?? errorMessage(error, tc)}</Alert>
        )}
        <FormActions onCancel={onClose}>
          <SubmitButton disabled={lacks} loading={add.isPending || update.isPending}>
            {field ? tc("common.save") : t("add")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}

function Choices({
  choices,
  error,
  onChange,
}: {
  choices: Choice[];
  error?: string;
  onChange: (choices: Choice[]) => void;
}) {
  const t = useTranslations("tables");
  const put = (at: number, part: Partial<Choice>) =>
    onChange(choices.map((c, i) => (i === at ? { ...c, ...part } : c)));
  return (
    <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
      <legend className="mb-1 p-0 text-sm font-medium">{t("choices.title")}</legend>
      {choices.map((c, i) => (
        <div key={c.id || `new-${i}`} className="flex items-end gap-2">
          <TextInput
            className="min-w-0 flex-1"
            label={t("choices.name")}
            maxLength={80}
            value={c.name}
            onChange={(e) => put(i, { name: e.currentTarget.value })}
          />
          <div className="w-[130px] shrink-0">
            <ColorSelect value={c.color ?? "grey"} onChange={(color) => put(i, { color })} />
          </div>
          <Tooltip label={t("choices.remove")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              size={36}
              aria-label={t("choices.removeOne", { name: c.name })}
              data-does={t("choices.remove")}
              onClick={() => onChange(choices.filter((_, at) => at !== i))}
            >
              <IconX size={15} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </div>
      ))}
      {error && <Alert color="red">{error}</Alert>}
      <Button
        className="self-start"
        size="compact-sm"
        variant="default"
        leftSection={<IconPlus size={14} aria-hidden="true" />}
        // Each new one with a colour of its own, as long as there are some.
        onClick={() =>
          onChange([...choices, { id: "", name: "", color: COLORS[choices.length % COLORS.length]! }])
        }
      >
        {t("choices.add")}
      </Button>
    </fieldset>
  );
}

function OtherTable({ value, onChange }: { value: string | null; onChange: (id: string | null) => void }) {
  const t = useTranslations("tables");
  const tables = useTables();
  return (
    <Select
      label={t("fields.table")}
      description={t("fields.tableAbout")}
      required
      allowDeselect={false}
      value={value}
      onChange={onChange}
      data={(tables.data ?? []).map((x) => ({ value: x.id, label: x.name }))}
    />
  );
}

/** What a column computes, written with the names the other columns have in a formula. */
function Formula({
  table,
  field,
  value,
  error,
  onChange,
}: {
  table: TableDetail;
  field: Field | null;
  value: string;
  error?: string;
  onChange: (formula: string) => void;
}) {
  const t = useTranslations("tables");
  const known = table.fields.filter(
    (f) => f.id !== field?.id && (f.kind === "number" || f.kind === "money" || f.kind === "checkbox"),
  );
  return (
    <div className="flex flex-col gap-2">
      <TextInput
        label={t("fields.formula")}
        description={t("fields.formulaAbout")}
        required
        dir="ltr"
        maxLength={500}
        value={value}
        error={error}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      {known.length > 0 ? (
        <div className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
          <span>{t("fields.formulaPut")}</span>
          {known.map((f) => (
            <Button
              key={f.id}
              size="compact-xs"
              variant="light"
              onClick={() => onChange(`${value}${value && !value.endsWith(" ") ? " " : ""}${f.key}`)}
            >
              {f.name}
            </Button>
          ))}
        </div>
      ) : (
        <p className="m-0 text-xs text-muted">{t("fields.formulaNothing")}</p>
      )}
    </div>
  );
}
