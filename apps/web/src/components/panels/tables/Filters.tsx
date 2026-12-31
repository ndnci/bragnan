"use client";

import { ActionIcon, Button, NumberInput, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import {
  needsValue,
  opsOf,
  type Condition,
  type Field,
  type Labels,
  type Op,
  type TableDetail,
} from "@/lib/tables";
import { DateField } from "../../DateField";
import { FormModal } from "../../FormModal";
import { MultiSelect, Select } from "../../Select";
import { Empty } from "../ui";
import { CellEditor } from "./CellEditor";
import { KIND_ICONS } from "./kinds";
import type { Viewing } from "./useView";

/** Days said from today, which stay right tomorrow; `day` picks one in the calendar. */
const FROM_TODAY = ["today", "today-7", "today-30", "today+7", "today+30"] as const;

/** Which rows are shown: conditions on the columns, all of them or one of them. */
export function Filters({
  table,
  viewing,
  labels,
  opened,
  onClose,
}: {
  table: TableDetail;
  viewing: Viewing;
  labels: Labels;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("tables");
  const { config, change } = viewing;
  const conditions = config.filter.conditions ?? [];
  const put = (now: Condition[]) => change({ filter: { ...config.filter, conditions: now } });
  const first = table.fields[0];
  return (
    <FormModal opened={opened} onClose={onClose} title={t("filter.title")} size="lg">
      <div className="flex flex-col gap-4">
        {conditions.length > 1 && (
          <SegmentedControl
            size="xs"
            className="self-start"
            aria-label={t("filter.which")}
            value={config.filter.any ? "any" : "all"}
            onChange={(v) => change({ filter: { ...config.filter, any: v === "any" } })}
            data={[
              { value: "all", label: t("filter.all") },
              { value: "any", label: t("filter.any") },
            ]}
          />
        )}
        {conditions.length === 0 ? (
          <Empty>{t("filter.none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0">
            {conditions.map((c, i) => {
              const field = table.fields.find((f) => f.key === c.field);
              if (!field) return null;
              return (
                <li key={i} className="flex flex-wrap items-end gap-2 rounded-xl border border-line p-3">
                  <OneCondition
                    table={table}
                    field={field}
                    condition={c}
                    labels={labels}
                    onChange={(now) => put(conditions.map((x, at) => (at === i ? now : x)))}
                  />
                  <Tooltip label={t("filter.remove")}>
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      size={36}
                      aria-label={t("filter.removeOne", { field: field.name })}
                      data-does={t("filter.remove")}
                      onClick={() => put(conditions.filter((_, at) => at !== i))}
                    >
                      <IconX size={15} aria-hidden="true" />
                    </ActionIcon>
                  </Tooltip>
                </li>
              );
            })}
          </ul>
        )}
        <div className="flex flex-wrap justify-between gap-2">
          <Button
            variant="default"
            leftSection={<IconPlus size={15} aria-hidden="true" />}
            onClick={() => first && put([...conditions, startOf(first)])}
          >
            {t("filter.add")}
          </Button>
          <Button onClick={onClose}>{t("filter.done")}</Button>
        </div>
      </div>
    </FormModal>
  );
}

/** The condition a column begins with: nothing is left out of the table before its value is chosen. */
export const startOf = (field: Field): Condition => ({
  field: field.key,
  op: opsOf(field.kind)[0]!,
  // The contract says no more of a value than that it is one.
  value: (field.kind === "checkbox" ? true : null) as unknown as Condition["value"],
});

function OneCondition({
  table,
  field,
  condition,
  labels,
  onChange,
}: {
  table: TableDetail;
  field: Field;
  condition: Condition;
  labels: Labels;
  onChange: (condition: Condition) => void;
}) {
  const t = useTranslations("tables");
  const day = field.kind === "date" || field.kind === "date_time";
  const op = condition.op;
  return (
    <>
      <Select
        className="min-w-[150px] flex-1"
        label={t("filter.field")}
        allowDeselect={false}
        value={field.key}
        data={table.fields.map((f) => {
          const Icon = KIND_ICONS[f.kind];
          return { value: f.key, label: f.name, icon: <Icon size={14} stroke={1.7} aria-hidden="true" /> };
        })}
        onChange={(key) => {
          const now = table.fields.find((f) => f.key === key);
          if (now) onChange(startOf(now));
        }}
      />
      {field.kind !== "checkbox" && (
        <Select
          className="min-w-[140px] flex-1"
          label={t("filter.op")}
          allowDeselect={false}
          value={op}
          data={opsOf(field.kind).map((o) => ({ value: o, label: t(`ops.${day ? "days" : "values"}.${o}`) }))}
          onChange={(o) => o && onChange({ ...condition, op: o as Op })}
        />
      )}
      {needsValue(op) && (
        <div className="min-w-[160px] flex-1">
          <Compared table={table} field={field} condition={condition} labels={labels} onChange={onChange} />
        </div>
      )}
    </>
  );
}

/** What a column is compared with: a day from today, choices of which one is enough, `me`. */
function Compared({
  table,
  field,
  condition,
  labels,
  onChange,
}: {
  table: TableDetail;
  field: Field;
  condition: Condition;
  labels: Labels;
  onChange: (condition: Condition) => void;
}) {
  const t = useTranslations("tables");
  const value = condition.value as unknown;
  const set = (v: unknown) => onChange({ ...condition, value: v as Condition["value"] });
  const many = Array.isArray(value) ? (value as string[]) : typeof value === "string" ? [value] : [];
  switch (field.kind) {
    case "checkbox":
      return (
        <Select
          label={t("filter.value")}
          allowDeselect={false}
          value={value === false ? "no" : "yes"}
          data={[
            { value: "yes", label: t("yes") },
            { value: "no", label: t("no") },
          ]}
          onChange={(v) => set(v === "yes")}
        />
      );
    case "date":
    case "date_time": {
      const near = FROM_TODAY.find((d) => d === value);
      const picks = near === undefined && value !== null;
      return (
        <div className="flex flex-col gap-2">
          <Select
            label={t("filter.value")}
            allowDeselect={false}
            value={near ?? (picks ? "day" : null)}
            data={[
              ...FROM_TODAY.map((d) => ({ value: d, label: t(`days.${d}`) })),
              { value: "day", label: t("days.day") },
            ]}
            onChange={(v) => set(v === "day" ? "" : v)}
          />
          {picks && (
            <DateField
              aria-label={t("days.day")}
              value={typeof value === "string" ? value : ""}
              onChange={set}
            />
          )}
        </div>
      );
    }
    case "choice":
    case "tags":
      return (
        <MultiSelect
          label={t("filter.value")}
          value={many}
          data={(field.options.choices ?? []).map((c) => ({ value: c.id ?? "", label: c.name }))}
          onChange={(v) => set(v.length > 0 ? v : null)}
        />
      );
    case "number":
    case "money":
    case "formula":
      return (
        <NumberInput
          label={t("filter.value")}
          value={typeof value === "number" ? value : ""}
          onChange={(v) => set(v === "" ? null : Number(v))}
        />
      );
    case "person": {
      const me = many.includes("me");
      return (
        <div className="flex flex-col gap-2">
          <Select
            label={t("filter.value")}
            allowDeselect={false}
            value={me ? "me" : "others"}
            data={[
              { value: "me", label: t("filter.me") },
              { value: "others", label: t("filter.these") },
            ]}
            onChange={(v) => set(v === "me" ? "me" : null)}
          />
          {!me && (
            <CellEditor
              field={field}
              value={many}
              labels={labels}
              workspaceId={table.workspace_id}
              onChange={(v) => set(Array.isArray(v) && v.length > 0 ? v : null)}
            />
          )}
        </div>
      );
    }
    case "file":
    case "row":
    case "task":
      return (
        <CellEditor
          field={field}
          label={t("filter.value")}
          value={many}
          labels={labels}
          workspaceId={table.workspace_id}
          onChange={(v) => set(Array.isArray(v) && v.length > 0 ? v : null)}
        />
      );
    default:
      return (
        <TextInput
          label={t("filter.value")}
          value={typeof value === "string" ? value : ""}
          onChange={(e) => set(e.currentTarget.value)}
        />
      );
  }
}
