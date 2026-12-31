"use client";

import { ActionIcon, Button, Input, Switch, TextInput, Tooltip } from "@mantine/core";
import { IconChevronDown, IconChevronUp, IconPlus, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect } from "react";
import type { TileConfig } from "@bragnan/client/pages";
import { MOST_STEPS, STEP_NOTE, STEP_WORDS, WORDED, type TileStep } from "@bragnan/client/timeline";
import { offers } from "@/lib/access";
import { useMe } from "@/lib/api";
import { useTable } from "@/lib/tables";
import { dayFields } from "@/lib/tableLooks";
import { DateTimeField } from "../DateField";
import { Explained } from "../Explain";
import { MultiSelect, Select } from "../Select";
import { TableFields } from "./fields";
import { useOptions, WhereField } from "./FollowFields";

const NEW: TileStep = { text: "" };

/** What a timeline shows: steps written here, the days of the data of the page, the rows of a table that has a day,
 *  and the calendar of whoever looks. */
export function TimelineFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.timeline");
  const td = useTranslations("pages.data");
  const shared = useOptions(["date", "places"]);
  const { steps, values, coming, calendar } = config;
  const calendars = offers(useMe().data, "calendar");
  // Something to write in at once, as long as nothing else is chosen.
  const written = steps ?? (values?.length || config.table_id || calendar ? [] : [NEW]);
  return (
    <>
      <Steps
        steps={written}
        error={errors.steps}
        onChange={(now) => onChange({ ...config, steps: now.length ? now : undefined })}
      />
      {(shared.length > 0 || !!values?.length) && (
        <MultiSelect
          label={t("shared")}
          description={t("sharedAbout")}
          placeholder={values?.length ? undefined : td("choose")}
          value={values ?? []}
          error={errors.values}
          data={shared}
          onChange={(names) => onChange({ ...config, values: names.length ? names : undefined })}
        />
      )}
      <TableFields
        label={t("table")}
        about={t("tableAbout")}
        config={config}
        errors={errors}
        // The columns of another table are others.
        onChange={(table) =>
          onChange({
            steps,
            values,
            coming,
            calendar,
            ...table,
            ...(table.table_id === config.table_id && {
              day_field: config.day_field,
              what_field: config.what_field,
              note_field: config.note_field,
            }),
          })
        }
      />
      {config.table_id && <Columns config={config} errors={errors} onChange={onChange} />}
      {(calendars || calendar) && (
        <Switch
          label={t("calendar")}
          description={t("calendarAbout")}
          checked={!!calendar}
          onChange={(e) => onChange({ ...config, calendar: e.currentTarget.checked || undefined })}
        />
      )}
      <Switch
        label={t("coming")}
        description={t("comingAbout")}
        checked={!!coming}
        onChange={(e) => onChange({ ...config, coming: e.currentTarget.checked || undefined })}
      />
    </>
  );
}

function Columns({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.timeline");
  const table = useTable(config.table_id);
  const fields = table.data?.fields ?? [];
  const days = dayFields(fields);
  const words = fields.filter((f) => WORDED.includes(f.kind));
  const first = days[0]?.key;
  // Most tables have one: nobody has to choose it.
  useEffect(() => {
    if (first && !config.day_field) onChange({ ...config, day_field: first });
  });
  const list = (of: typeof fields) => of.map((f) => ({ value: f.key, label: f.name }));
  return (
    <>
      <Select
        label={t("day")}
        allowDeselect={false}
        disabled={days.length === 0}
        data-reason-shown
        value={config.day_field ?? null}
        error={table.data && days.length === 0 ? t("noDay") : errors.day_field}
        data={list(days)}
        onChange={(day) => onChange({ ...config, day_field: day ?? undefined })}
      />
      <Select
        label={t("what")}
        clearable
        placeholder={t("whatFirst")}
        value={config.what_field ?? null}
        error={errors.what_field}
        data={list(words)}
        onChange={(what) => onChange({ ...config, what_field: what ?? undefined })}
      />
      <Select
        label={t("note")}
        clearable
        placeholder={t("noNote")}
        value={config.note_field ?? null}
        error={errors.note_field}
        data={list(words)}
        onChange={(note) => onChange({ ...config, note_field: note ?? undefined })}
      />
      <WhereField
        table={config.table_id!}
        where={config.where ?? []}
        error={errors.where}
        onChange={(where) => onChange({ ...config, where: where.length ? where : undefined })}
      />
    </>
  );
}

function Steps({
  steps,
  error,
  onChange,
}: {
  steps: TileStep[];
  error?: string;
  onChange: (steps: TileStep[]) => void;
}) {
  const t = useTranslations("pages.timeline");
  const tips = useTranslations("tips.pages");
  const change = (i: number, by: Partial<TileStep>) =>
    onChange(steps.map((s, n) => (n === i ? { ...s, ...by } : s)));
  const move = (i: number, to: number) => {
    const now = [...steps];
    now.splice(to, 0, ...now.splice(i, 1));
    onChange(now);
  };
  return (
    <Input.Wrapper label={t("steps")} description={t("stepsAbout")} error={error} labelElement="div">
      {steps.length > 0 && (
        <ol className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
          {steps.map((s, i) => (
            <li key={i} className="flex flex-col gap-2 rounded-xl border border-line p-2.5">
              <div className="flex items-center gap-1">
                <TextInput
                  className="min-w-0 flex-1"
                  data-autofocus={i === 0 || undefined}
                  aria-label={t("text", { n: i + 1 })}
                  placeholder={t("textHint")}
                  maxLength={STEP_WORDS}
                  value={s.text}
                  onChange={(e) => change(i, { text: e.currentTarget.value })}
                />
                {/* The days put the others in order. */}
                {!s.day && i > 0 && (
                  <Act label={t("up", { n: i + 1 })} onClick={() => move(i, i - 1)}>
                    <IconChevronUp size={16} aria-hidden="true" />
                  </Act>
                )}
                {!s.day && i < steps.length - 1 && (
                  <Act label={t("down", { n: i + 1 })} onClick={() => move(i, i + 1)}>
                    <IconChevronDown size={16} aria-hidden="true" />
                  </Act>
                )}
                <Act
                  label={t("remove", { n: i + 1 })}
                  onClick={() => onChange(steps.filter((_, n) => n !== i))}
                >
                  <IconTrash size={15} aria-hidden="true" />
                </Act>
              </div>
              <div className="flex flex-wrap gap-2">
                <DateTimeField
                  className="min-w-0 flex-[1_1_170px]"
                  size="xs"
                  aria-label={t("when", { n: i + 1 })}
                  placeholder={t("whenHint")}
                  clearable
                  timeOptional
                  date={s.day ?? ""}
                  time={s.time ?? ""}
                  onChange={(day, time) =>
                    change(i, { day: day || undefined, time: (day && time) || undefined })
                  }
                />
                <TextInput
                  className="min-w-0 flex-[2_1_170px]"
                  size="xs"
                  aria-label={t("noteOf", { n: i + 1 })}
                  placeholder={t("noteHint")}
                  maxLength={STEP_NOTE}
                  value={s.note ?? ""}
                  onChange={(e) => change(i, { note: e.currentTarget.value || undefined })}
                />
              </div>
            </li>
          ))}
        </ol>
      )}
      {steps.length < MOST_STEPS && (
        <Explained info={tips("stepNew")}>
          <Button
            className="mt-2"
            size="compact-sm"
            variant="subtle"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => onChange([...steps, NEW])}
          >
            {t("add")}
          </Button>
        </Explained>
      )}
    </Input.Wrapper>
  );
}

function Act({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <Tooltip label={label}>
      <ActionIcon variant="subtle" color="gray" size={28} aria-label={label} onClick={onClick}>
        {children}
      </ActionIcon>
    </Tooltip>
  );
}
