"use client";

import { Button, NumberInput, SegmentedControl, Switch, TagsInput, TextInput } from "@mantine/core";
import {
  IconCalendar,
  IconLetterCase,
  IconListDetails,
  IconMapPin,
  IconNumber123,
  IconRoute,
  IconToggleRight,
  type Icon,
} from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { createElement, useMemo, useState } from "react";
import {
  MEASURES,
  MOST_CHOICES,
  UNITS,
  VALUE_KINDS,
  waysOf,
  type ValueKind,
  type ValueShape,
  type ValueWay,
} from "@bragnan/client/values";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { usePages, isOwn } from "@/lib/pages";
import { currencyOptions } from "@/lib/reference";
import { useTable, useTables } from "@/lib/tables";
import {
  useCreateValue,
  useMyValues,
  useUpdateValue,
  type PageValue,
  type PageValueRequest,
} from "@/lib/values";
import { Alert } from "../Alert";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { MultiSelect, Select } from "../Select";
import { ApiFields, type ApiSource } from "./ApiFields";
import { ValueInput } from "./ValueInput";

const ICONS: Record<ValueKind, Icon> = {
  number: IconNumber123,
  text: IconLetterCase,
  date: IconCalendar,
  choice: IconListDetails,
  switch: IconToggleRight,
  place: IconMapPin,
  places: IconRoute,
};
export const kindIcon = (kind: string): Icon => ICONS[kind as ValueKind] ?? IconLetterCase;

interface TableSource {
  table_id?: string;
  view_id?: string | null;
  field?: string | null;
  measure?: (typeof MEASURES)[number] | null;
}
const sourceOf = (value?: PageValue) =>
  (value?.source ?? null) as ({ from: ValueWay; formula?: string } & TableSource & ApiSource) | null;

/** New data for pages, or one that is there: what it is, where it comes from, and which pages have it (ADR-0285). */
export function ValueWindow({
  value,
  page,
  kind,
  onClose,
  onMade,
}: {
  value?: PageValue;
  /** The page it is made from. */
  page?: string;
  /** What the widget that asks for it needs. */
  kind?: ValueKind;
  onClose: () => void;
  /** Once it is there: by its name, for what asked for it. */
  onMade?: (value: PageValue) => void;
}) {
  const t = useTranslations("pages.data");
  return (
    <FormModal opened onClose={onClose} title={value ? t("change") : t("new")} size="md">
      <ValueForm value={value} page={page} wanted={kind} onClose={onClose} onMade={onMade} />
    </FormModal>
  );
}

function ValueForm({
  value,
  page,
  wanted,
  onClose,
  onMade,
}: {
  value?: PageValue;
  page?: string;
  wanted?: ValueKind;
  onClose: () => void;
  onMade?: (value: PageValue) => void;
}) {
  const t = useTranslations("pages.data");
  const tc = useTranslations();
  const create = useCreateValue();
  const update = useUpdateValue();
  const saving = value ? update : create;
  const errors = fieldErrors(saving.error, tc);
  const given = sourceOf(value);
  const [label, setLabel] = useState(value?.label ?? "");
  const [kind, setKind] = useState<ValueKind>(value?.kind ?? wanted ?? "number");
  const [chosenFrom, setFrom] = useState<ValueWay>(given?.from ?? "typed");
  const [formula, setFormula] = useState(given?.formula ?? "");
  const [table, setTable] = useState<TableSource>(given?.from === "table" ? given : {});
  const [inApi, setInApi] = useState<ApiSource>(given?.from === "api" ? given : {});
  const [shape, setShape] = useState<ValueShape>(value?.shape ?? {});
  const [worth, setWorth] = useState<unknown>(given ? null : (value?.value ?? null));
  const [everywhere, setEverywhere] = useState(value?.everywhere ?? true);
  const [pages, setPages] = useState<string[]>(value ? value.pages : page ? [page] : []);
  const own = (usePages().data ?? []).filter(isOwn);

  const ways = waysOf(kind);
  const from = ways.includes(chosenFrom) ? chosenFrom : "typed";
  const kept: ValueShape =
    kind === "number"
      ? { unit: shape.unit || undefined, min: shape.min, max: shape.max, step: shape.step }
      : kind === "choice"
        ? { choices: shape.choices ?? [] }
        : {};
  const lacks =
    !label.trim() ||
    (kind === "choice" && !shape.choices?.length) ||
    (from === "formula" && !formula.trim()) ||
    (from === "table" && !table.table_id) ||
    (from === "api" && (!inApi.connection_id || !inApi.path?.trim() || inApi.pointer === undefined));
  const known = [
    "label",
    "value",
    "formula",
    "table_id",
    "connection_id",
    "path",
    "pointer",
    "every",
    "choices",
    "unit",
    "min",
    "max",
    "step",
    "pages",
  ].some((f) => errors[f]);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        // This form is in a window that another form opened.
        e.stopPropagation();
        const body: PageValueRequest = {
          label: label.trim(),
          shape: kept as PageValueRequest["shape"],
          source: (from === "typed"
            ? null
            : from === "formula"
              ? { from, formula }
              : from === "api"
                ? { every: 60, ...inApi, from }
                : { ...table, from }) as PageValueRequest["source"],
          everywhere,
          ...(!everywhere && { pages }),
          ...(from === "typed" && { value: worth as PageValueRequest["value"] }),
        };
        const onSuccess = (now: PageValue) => {
          onMade?.(now);
          onClose();
        };
        if (value) update.mutate({ id: value.id, ...body }, { onSuccess });
        else create.mutate({ kind, ...body }, { onSuccess });
      }}
    >
      <TextInput
        data-autofocus
        label={t("label")}
        description={value ? t("nameStays", { name: `{{${value.name}}}` }) : t("labelAbout")}
        required
        maxLength={80}
        value={label}
        error={errors.label}
        onChange={(e) => setLabel(e.currentTarget.value)}
      />
      {!value && !wanted && (
        <Select
          label={t("kind")}
          allowDeselect={false}
          value={kind}
          data={VALUE_KINDS.map((k) => ({
            value: k,
            label: t(`kinds.${k}.name`),
            hint: t(`kinds.${k}.about`),
            icon: createElement(ICONS[k], { size: 16, "aria-hidden": true }),
          }))}
          onChange={(k) => {
            setKind(k as ValueKind);
            setWorth(k === "switch" ? false : null);
          }}
        />
      )}
      {ways.length > 1 && (
        <fieldset className="m-0 border-0 p-0">
          <legend className="mb-1.5 p-0 text-sm font-medium">{t("from")}</legend>
          <SegmentedControl
            fullWidth
            aria-label={t("from")}
            value={from}
            data={ways.map((w) => ({ value: w, label: t(`ways.${w}`) }))}
            onChange={(w) => setFrom(w as ValueWay)}
          />
          <p className="m-0 mt-1.5 text-xs text-muted">{t(`waysAbout.${from}`)}</p>
        </fieldset>
      )}
      {from === "formula" && (
        <FormulaField formula={formula} error={errors.formula} except={value?.name} onChange={setFormula} />
      )}
      {from === "table" && <TableFields table={table} errors={errors} onChange={setTable} />}
      {from === "api" && (
        <ApiFields
          source={inApi}
          kind={kind}
          choices={shape.choices ?? []}
          errors={errors}
          onChange={setInApi}
        />
      )}
      {kind === "choice" && (
        <TagsInput
          label={t("choices")}
          description={t("choicesAbout")}
          required
          acceptValueOnBlur
          maxTags={MOST_CHOICES}
          maxLength={80}
          value={shape.choices ?? []}
          error={errors.choices}
          onChange={(choices) =>
            setShape({ ...shape, choices: choices.map((c) => c.trim()).filter(Boolean) })
          }
        />
      )}
      {kind === "number" && (
        <UnitSelect
          unit={shape.unit ?? null}
          error={errors.unit}
          onChange={(unit) => setShape({ ...shape, unit })}
        />
      )}
      {kind === "number" && from === "typed" && (
        <div className="grid grid-cols-3 gap-2">
          {(["min", "max", "step"] as const).map((k) => (
            <NumberInput
              key={k}
              label={t(k)}
              hideControls
              min={k === "step" ? 0 : undefined}
              value={shape[k] ?? ""}
              error={errors[k]}
              onChange={(n) => setShape({ ...shape, [k]: typeof n === "number" ? n : null })}
            />
          ))}
          <p className="col-span-3 m-0 text-xs text-muted">{t("limitsAbout")}</p>
        </div>
      )}
      {from === "typed" && (
        <ValueInput
          value={{ name: "", kind, value: worth, shape: kept }}
          label={t("worth")}
          error={errors.value}
          onChange={setWorth}
        />
      )}
      <Switch
        label={t("everywhere")}
        description={t("everywhereAbout")}
        checked={everywhere}
        onChange={(e) => setEverywhere(e.currentTarget.checked)}
      />
      {!everywhere && (
        <MultiSelect
          label={t("pages")}
          placeholder={pages.length === 0 ? t("pagesChoose") : undefined}
          value={pages}
          error={errors.pages}
          data={own.map((p) => ({ value: p.id, label: p.name }))}
          onChange={setPages}
        />
      )}
      {saving.isError && !known && <Alert color="red">{errorMessage(saving.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={lacks} loading={saving.isPending}>
          {value ? tc("common.save") : t("make")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function FormulaField({
  formula,
  error,
  except,
  onChange,
}: {
  formula: string;
  error?: string;
  /** The one that is being written: it cannot need itself. */
  except?: string;
  onChange: (formula: string) => void;
}) {
  const t = useTranslations("pages.data");
  const known = (useMyValues().data ?? []).filter(
    (v) => v.name !== except && ["number", "date", "switch", "places"].includes(v.kind),
  );
  return (
    <div className="flex flex-col gap-2">
      <TextInput
        label={t("formula")}
        description={t("formulaAbout")}
        required
        dir="ltr"
        maxLength={500}
        value={formula}
        error={error}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      <PutIn
        values={known}
        onPut={(v) => onChange(`${formula}${formula && !formula.endsWith(" ") ? " " : ""}${v.name}`)}
      />
    </div>
  );
}

/** The data there is, each put in a text or a formula by one click. */
export function PutIn({
  values,
  onPut,
}: {
  values: readonly { name: string; label?: string }[];
  onPut: (value: { name: string }) => void;
}) {
  const t = useTranslations("pages.data");
  if (values.length === 0) return null;
  return (
    <div className="flex max-h-[84px] flex-wrap items-center gap-1.5 overflow-y-auto text-xs text-muted">
      <span>{t("putIn")}</span>
      {values.map((v) => (
        <Button key={v.name} size="compact-xs" variant="light" onClick={() => onPut(v)}>
          {v.label ?? v.name}
        </Button>
      ))}
    </div>
  );
}

const COUNT = "count";

function TableFields({
  table,
  errors,
  onChange,
}: {
  table: TableSource;
  errors: Record<string, string>;
  onChange: (table: TableSource) => void;
}) {
  const t = useTranslations("pages.data");
  const tt = useTranslations("pages.tile");
  const tl = useTranslations("tables.looks");
  const tables = useTables();
  const detail = useTable(table.table_id).data;
  const views = detail?.views ?? [];
  const numbers = (detail?.fields ?? []).filter((f) => ["number", "money", "formula"].includes(f.kind));
  return (
    <>
      <Select
        label={tt("table")}
        placeholder={tt("tableChoose")}
        nothingFoundMessage={tt("noTable")}
        required
        allowDeselect={false}
        value={table.table_id ?? null}
        error={errors.table_id}
        data={(tables.data ?? []).map((x) => ({
          value: x.id,
          label: x.name,
          hint: x.description ?? undefined,
        }))}
        onChange={(table_id) => onChange(table_id ? { table_id } : {})}
      />
      {views.length > 0 && (
        <Select
          label={tt("view")}
          description={t("viewAbout")}
          clearable
          placeholder={tt("viewAll")}
          value={table.view_id ?? null}
          data={views.map((v) => ({ value: v.id, label: v.name }))}
          onChange={(view_id) => onChange({ ...table, view_id })}
        />
      )}
      {detail && (
        <Select
          label={t("counted")}
          allowDeselect={false}
          value={table.field ? `${table.measure ?? "sum"}:${table.field}` : COUNT}
          data={[
            { value: COUNT, label: t("rows") },
            ...numbers.flatMap((f) =>
              MEASURES.map((m) => ({
                value: `${m}:${f.key}`,
                label: tl(`measureOf.${m}`, { field: f.name }),
              })),
            ),
          ]}
          onChange={(chosen) => {
            const measure = MEASURES.find((m) => chosen?.startsWith(`${m}:`));
            onChange({
              table_id: table.table_id,
              view_id: table.view_id,
              ...(measure && { measure, field: chosen!.slice(measure.length + 1) }),
            });
          }}
        />
      )}
    </>
  );
}

/** What a number counts: a unit, a currency, or a word of the person. */
function UnitSelect({
  unit,
  error,
  onChange,
}: {
  unit: string | null;
  error?: string;
  onChange: (unit: string | null) => void;
}) {
  const t = useTranslations("pages.data");
  const tc = useTranslations("common.currencies");
  const locale = useLocale();
  const data = useMemo(() => {
    const money = currencyOptions(unit && /^[A-Z]{3}$/.test(unit) ? unit : null, locale, {
      common: tc("common"),
      others: tc("others"),
    });
    return [{ group: t("units"), items: UNITS.map((u) => ({ value: u, label: u })) }, ...money];
  }, [unit, locale, t, tc]);
  return (
    <Select
      label={t("unit")}
      description={t("unitAbout")}
      placeholder={t("unitNone")}
      clearable
      creatable
      value={unit}
      error={error}
      data={data}
      onChange={(u) => onChange(u ? u.slice(0, 20) : null)}
    />
  );
}
