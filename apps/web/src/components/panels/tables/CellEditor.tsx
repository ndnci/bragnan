"use client";

import { isAsking } from "@bragnan/client/asking";
import { Checkbox, ColorSwatch, NumberInput, Textarea, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { useAssignables, useFiles, useTasks } from "@/lib/api";
import {
  titleField,
  useRowChoices,
  useTable,
  useUpdateField,
  type Cell,
  type Field,
  type Labels,
} from "@/lib/tables";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { DateField, DateTimeField } from "../../DateField";
import { MultiSelect, Select } from "../../Select";
import { mantineColor } from "../tasks/meta";
import { useNotify } from "../ui";
import { useNumbers, useWords } from "./CellView";

type Props = {
  field: Field;
  value: Cell;
  labels: Labels;
  onChange: (value: Cell) => void;
  /** The workspace of the table: its people are those who can be named. */
  workspaceId: string;
  /** Above the field; without it, the name of the column is only read aloud. */
  label?: ReactNode;
  error?: ReactNode;
  disabled?: boolean;
  autoFocus?: boolean;
};

const list = (value: Cell): string[] =>
  Array.isArray(value) ? value : typeof value === "string" && value ? [value] : [];

/** Writes the value of a cell, with the field that suits its column: nobody types what can be picked. */
export function CellEditor({
  field,
  value,
  labels,
  onChange,
  workspaceId,
  label,
  error,
  disabled,
  autoFocus,
}: Props) {
  const t = useTranslations("tables");
  const tz = useTimeZone();
  const number = useNumbers();
  const common = {
    label,
    error,
    disabled,
    "aria-label": label ? undefined : field.name,
    "data-autofocus": autoFocus || undefined,
  };
  const text = typeof value === "string" ? value : "";
  switch (field.kind) {
    case "long_text":
      return (
        <Textarea
          {...common}
          autosize
          minRows={3}
          maxRows={14}
          maxLength={20000}
          dir="auto"
          value={text}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
    case "number":
    case "money":
      return (
        <NumberInput
          {...common}
          value={typeof value === "number" ? value : ""}
          decimalScale={field.options.decimals ?? undefined}
          rightSectionWidth={64}
          rightSection={
            <span className="truncate pe-2 text-xs text-muted">
              {field.kind === "money" ? field.options.currency : field.options.unit}
            </span>
          }
          onChange={(v) => onChange(v === "" ? null : Number(v))}
        />
      );
    case "formula":
      return (
        <TextInput
          {...common}
          readOnly
          description={t("computed")}
          value={typeof value === "number" ? number(field, value) : ""}
        />
      );
    case "checkbox":
      return (
        <Checkbox
          label={label ?? field.name}
          error={error}
          disabled={disabled}
          data-reason-shown // Its window says that the table can only be read.
          checked={value === true}
          onChange={(e) => onChange(e.currentTarget.checked)}
        />
      );
    case "date":
      return <DateField {...common} clearable value={text} onChange={(v) => onChange(v || null)} />;
    case "date_time": {
      const at = text ? zonedParts(text, tz) : { date: "", time: "" };
      return (
        <DateTimeField
          {...common}
          clearable
          date={at.date}
          time={at.time}
          onChange={(date, time) => onChange(date ? zonedToIso(date, time || "09:00", tz) : null)}
        />
      );
    }
    case "choice":
    case "tags":
      return <Choices {...{ field, value, onChange, common }} />;
    case "person":
      return <People {...{ value, labels, onChange, workspaceId, common }} />;
    case "file":
      return <Files {...{ value, labels, onChange, workspaceId, common }} />;
    case "task":
      return <Tasks {...{ value, labels, onChange, common }} />;
    case "row":
      return <Rows {...{ field, value, labels, onChange, common }} />;
    default:
      return (
        <TextInput
          {...common}
          type={field.kind === "email" ? "email" : field.kind === "phone" ? "tel" : "text"}
          inputMode={field.kind === "url" ? "url" : undefined}
          dir={field.kind === "text" ? "auto" : "ltr"}
          maxLength={2000}
          value={text}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
  }
}

type Shared = {
  common: {
    label?: ReactNode;
    error?: ReactNode;
    disabled?: boolean;
    "aria-label"?: string;
    "data-autofocus"?: boolean;
  };
  value: Cell;
  onChange: (value: Cell) => void;
};

/** The choices of the column; one that is missing is made from the list itself. */
function Choices({ field, value, onChange, common }: Shared & { field: Field }) {
  const t = useTranslations("tables");
  const update = useUpdateField(field.table_id);
  const notify = useNotify();
  const choices = field.options.choices ?? [];
  const data = choices.map((c) => ({
    value: c.id ?? "",
    label: c.name,
    icon: (
      <ColorSwatch
        size={12}
        withShadow={false}
        color={`var(--mantine-color-${mantineColor(c.color ?? "grey")}-6)`}
        aria-hidden="true"
      />
    ),
  }));
  const add = (typed: string) => {
    const name = typed.trim();
    if (!name) return notify.warn(t("choices.typeFirst"));
    update.mutate(
      {
        field: field.id,
        options: { ...field.options, choices: [...choices, { id: "", name, color: "grey" }] },
      },
      {
        onError: notify.error,
        onSuccess: ({ field: now }) => {
          const made = now.options.choices?.find((c) => c.name === name)?.id;
          if (made) onChange(field.kind === "tags" ? [...list(value), made] : made);
        },
      },
    );
  };
  const actions = [{ label: t("choices.add"), icon: <IconPlus size={14} aria-hidden="true" />, run: add }];
  return field.kind === "tags" ? (
    <MultiSelect {...common} data={data} value={list(value)} onChange={onChange} actions={actions} />
  ) : (
    <Select
      {...common}
      data={data}
      value={list(value)[0] ?? null}
      clearable
      onChange={onChange}
      actions={actions}
    />
  );
}

type Named = Shared & { labels: Labels };

/** Those chosen stay in the list, whatever is searched. */
function withChosen(data: { value: string; label: string }[], value: Cell, labels: Labels, gone: string) {
  const there = new Set(data.map((d) => d.value));
  return [
    ...list(value)
      .filter((id) => !there.has(id))
      .map((id) => ({ value: id, label: labels[id] ?? gone, always: false })),
    ...data,
  ];
}

function People({ value, labels, onChange, workspaceId, common }: Named & { workspaceId: string }) {
  const t = useTranslations("tables");
  const people = useAssignables();
  const data = (people.data ?? [])
    .filter((p) => p.workspace_id === workspaceId)
    .map((p) => ({ value: p.user_id, label: p.display_name }));
  return (
    <MultiSelect
      {...common}
      data={withChosen(data, value, labels, t("gone"))}
      value={list(value)}
      onChange={onChange}
      nothingFoundMessage={t("nobody")}
    />
  );
}

function Files({ value, labels, onChange, workspaceId, common }: Named & { workspaceId: string }) {
  const t = useTranslations("tables");
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const files = useFiles({ workspace_id: workspaceId, q: q || undefined });
  const data = (files.data?.files ?? []).map((f) => ({ value: f.id, label: f.name }));
  return (
    <MultiSelect
      {...common}
      data={withChosen(data, value, labels, t("gone"))}
      value={list(value)}
      onChange={onChange}
      searchValue={search}
      onSearchChange={setSearch}
      searching={search.trim() !== q || isAsking(files)}
      nothingFoundMessage={t("noFile")}
    />
  );
}

function Tasks({ value, labels, onChange, common }: Named) {
  const t = useTranslations("tables");
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const tasks = useTasks({ place: "all", q: q || undefined, sort: "updated" });
  const data = (tasks.data ?? []).map((x) => ({ value: x.id, label: x.title }));
  return (
    <MultiSelect
      {...common}
      data={withChosen(data, value, labels, t("gone"))}
      value={list(value)}
      onChange={onChange}
      searchValue={search}
      onSearchChange={setSearch}
      searching={search.trim() !== q || isAsking(tasks)}
      nothingFoundMessage={t("noTask")}
    />
  );
}

/** Rows of another table, by the column that names them. */
function Rows({ field, value, labels, onChange, common }: Named & { field: Field }) {
  const t = useTranslations("tables");
  const words = useWords();
  const other = field.options.table_id;
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 200);
  const table = useTable(other);
  const rows = useRowChoices(other, q);
  const name = titleField(table.data?.fields ?? []);
  const data = (rows.data?.rows ?? []).map((r) => ({
    value: r.id,
    label: (name && words(name, (r.cells as Record<string, Cell>)[name.key])) || t("untitled"),
  }));
  return (
    <MultiSelect
      {...common}
      disabled={common.disabled || !other}
      data-reason-shown
      description={other ? undefined : t("linkedGone")}
      data={withChosen(data, value, labels, t("gone"))}
      value={list(value)}
      onChange={onChange}
      searchValue={search}
      onSearchChange={setSearch}
      searching={search.trim() !== q || isAsking(rows)}
      nothingFoundMessage={t("noRow")}
    />
  );
}
