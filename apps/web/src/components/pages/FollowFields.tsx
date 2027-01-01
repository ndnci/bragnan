"use client";

import { ActionIcon, Button, Input, SegmentedControl, Tooltip } from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState, type ReactNode } from "react";
import { COLUMNS_FOR, type FollowedColumn } from "@bragnan/client/values";
import { isOwn, type Page } from "@/lib/pages";
import { useTable } from "@/lib/tables";
import type { Option } from "@/lib/options";
import { DisabledReason } from "../Explain";
import { MultiSelect, Select } from "../Select";
import { usePageData, useWriteValue } from "./data";
import { kindIcon, ValueWindow } from "./ValueWindow";

/** The data of the page as options of a list, with what each is worth now. */
export function useOptions(kinds?: readonly string[]): Option[] {
  const { values } = usePageData();
  const write = useWriteValue();
  return values
    .filter((v) => !kinds || kinds.includes(v.kind))
    .map((v) => ({
      value: v.name,
      label: v.label ?? v.name,
      hint: write(v) ?? undefined,
      icon: createElement(kindIcon(v.kind), { size: 16, "aria-hidden": true }),
    }));
}

/** What a widget of data shows; what is missing is made from the list itself. */
export function NamesField({
  page,
  names,
  error,
  onChange,
}: {
  page: Page;
  names: string[];
  error?: string;
  onChange: (names: string[]) => void;
}) {
  const t = useTranslations("pages.data");
  const options = useOptions();
  const [making, setMaking] = useState(false);
  return (
    <>
      <MultiSelect
        data-autofocus
        label={t("shown")}
        description={t("shownAbout")}
        placeholder={names.length === 0 ? t("choose") : undefined}
        nothingFoundMessage={t("none")}
        required
        value={names}
        error={error}
        data={options}
        actions={isOwn(page) ? [{ label: t("new"), run: () => setMaking(true) }] : undefined}
        onChange={onChange}
      />
      {making && (
        <ValueWindow
          page={page.id}
          onClose={() => setMaking(false)}
          onMade={(v) => onChange([...names, v.name])}
        />
      )}
    </>
  );
}

/** What the formulas of an answer follow: only what a formula can count. */
export function FollowsField({
  names,
  error,
  onChange,
}: {
  names: string[];
  error?: string;
  onChange: (names: string[]) => void;
}) {
  const t = useTranslations("pages.data");
  const options = useOptions(["number", "date", "switch", "places"]);
  return (
    <MultiSelect
      label={t("follows")}
      description={t("followsAbout")}
      placeholder={names.length === 0 ? t("choose") : undefined}
      nothingFoundMessage={t("noneToFollow")}
      value={names}
      error={error}
      data={options}
      onChange={onChange}
    />
  );
}

/** A widget with a place or a day of its own, or that of a value that other widgets follow too. */
export function FollowField({
  page,
  kind,
  name,
  error,
  onChange,
  children,
}: {
  page: Page;
  kind: "place" | "date" | "number";
  /** The value it follows; empty while it is being chosen, nothing when it has its own. */
  name?: string;
  error?: string;
  onChange: (name: string | undefined) => void;
  /** Where its own is chosen. */
  children: ReactNode;
}) {
  const t = useTranslations("pages.data");
  const options = useOptions([kind]);
  const [making, setMaking] = useState(false);
  const shares = name !== undefined;
  return (
    <div className="flex flex-col gap-3">
      <SegmentedControl
        className="self-start"
        size="xs"
        aria-label={t("whose")}
        value={shares ? "shared" : "own"}
        data={[
          { value: "own", label: t(`own.${kind}`) },
          { value: "shared", label: t("shared") },
        ]}
        onChange={(v) => onChange(v === "shared" ? (options[0]?.value ?? "") : undefined)}
      />
      {shares ? (
        <Select
          label={t("followed")}
          description={t("followedAbout")}
          placeholder={t("choose")}
          nothingFoundMessage={t("none")}
          allowDeselect={false}
          value={name || null}
          error={error}
          data={options}
          actions={isOwn(page) ? [{ label: t("new"), run: () => setMaking(true) }] : undefined}
          onChange={(v) => v && onChange(v)}
        />
      ) : (
        children
      )}
      {making && (
        <ValueWindow
          page={page.id}
          kind={kind}
          onClose={() => setMaking(false)}
          onMade={(v) => v.kind === kind && onChange(v.name)}
        />
      )}
    </div>
  );
}

/** Only the rows that match the data of the page: its column, then what it follows. */
export function WhereField({
  table,
  where,
  error,
  onChange,
}: {
  table: string;
  where: FollowedColumn[];
  error?: string;
  onChange: (where: FollowedColumn[]) => void;
}) {
  const t = useTranslations("pages.data");
  const tips = useTranslations("tips.pages");
  const { values } = usePageData();
  const fields = useTable(table).data?.fields ?? [];
  const options = useOptions(Object.keys(COLUMNS_FOR));
  const columnsOf = (name: string) => {
    const kinds = COLUMNS_FOR[values.find((v) => v.name === name)?.kind ?? ""] ?? [];
    return fields.filter((f) => kinds.includes(f.kind));
  };
  const possible = options.find((o) => columnsOf(o.value).length > 0);
  const change = (i: number, by: Partial<FollowedColumn>) =>
    onChange(where.map((w, n) => (n === i ? { ...w, ...by } : w)));
  return (
    <Input.Wrapper label={t("where")} description={t("whereAbout")} error={error} labelElement="div">
      {where.length > 0 && (
        <ul className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
          {where.map((w, i) => (
            <li key={i} className="flex items-center gap-2">
              <Select
                className="min-w-0 flex-1"
                aria-label={t("whereColumn", { n: i + 1 })}
                allowDeselect={false}
                value={w.field}
                data={columnsOf(w.value).map((f) => ({ value: f.key, label: f.name }))}
                onChange={(field) => field && change(i, { field })}
              />
              <span aria-hidden="true" className="text-sm text-muted">
                =
              </span>
              <Select
                className="min-w-0 flex-1"
                aria-label={t("whereValue", { n: i + 1 })}
                allowDeselect={false}
                value={w.value}
                data={options}
                onChange={(value) => {
                  if (!value) return;
                  const columns = columnsOf(value);
                  // Another kind of data does not go with the same column.
                  const field = columns.some((f) => f.key === w.field) ? w.field : columns[0]?.key;
                  if (field) change(i, { value, field });
                }}
              />
              <Tooltip label={t("whereRemove", { n: i + 1 })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("whereRemove", { n: i + 1 })}
                  onClick={() => onChange(where.filter((_, n) => n !== i))}
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      <DisabledReason
        reason={possible ? null : t("whereNone")}
        info={tips("dataWhere")}
        className="mt-2 inline-flex"
      >
        <Button
          size="compact-sm"
          variant="subtle"
          disabled={!possible}
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() =>
            possible &&
            onChange([...where, { value: possible.value, field: columnsOf(possible.value)[0]!.key }])
          }
        >
          {t("whereAdd")}
        </Button>
      </DisabledReason>
    </Input.Wrapper>
  );
}
