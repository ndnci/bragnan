"use client";

import { Loader, SegmentedControl, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { ApiError } from "@bragnan/sdk";
import { useDebouncedValue } from "@mantine/hooks";
import { IconFileSpreadsheet } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { FormActions, FormModal } from "@/components/FormModal";
import { SubmitButton } from "@/components/Explain";
import { MultiSelect, Select } from "@/components/Select";
import { useFiles, useStartTraining, useTrainingTable } from "@/lib/api";
import { errorMessage, saidHere } from "@/lib/errors";
import { goalOf, isTable } from "@/lib/training";

/** Why the server refuses a table or a column, in the words of this screen when it has them. */
export function useReason() {
  const t = useTranslations("training");
  const tc = useTranslations();
  return (error: unknown): string => {
    saidHere(error);
    const code = error instanceof ApiError ? error.fields[0]?.code : undefined;
    return code && t.has(`reasons.${code}`) ? t(`reasons.${code}`) : errorMessage(error, tc);
  };
}

/** A table of Files. The list is the server's search, so that no file is out of reach. */
export function TableSelect({
  value,
  onChange,
  label,
  description,
}: {
  value: string | null;
  onChange: (id: string | null) => void;
  label: string;
  description?: string;
}) {
  const t = useTranslations("training");
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 250);
  const files = useFiles({ q: q || ".csv" });
  const tables = (files.data?.files ?? []).filter(isTable);
  return (
    <Select
      required
      label={label}
      description={description}
      placeholder={t("form.tablePlaceholder")}
      nothingFoundMessage={files.isPending ? t("form.looking") : t("form.noTable")}
      leftSection={<IconFileSpreadsheet size={16} aria-hidden="true" />}
      data={tables.map((f) => ({ value: f.id, label: f.name }))}
      searchValue={search}
      onSearchChange={setSearch}
      value={value}
      onChange={onChange}
    />
  );
}

/** What to foresee, from which table: four questions, each once the one before is answered. */
export function NewTraining({
  opened,
  onClose,
  onStarted,
}: {
  opened: boolean;
  onClose: () => void;
  onStarted: (id: string) => void;
}) {
  const t = useTranslations("training");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("new")}>
      {opened && <Form onClose={onClose} onStarted={onStarted} />}
    </FormModal>
  );
}

function Form({ onClose, onStarted }: { onClose: () => void; onStarted: (id: string) => void }) {
  const t = useTranslations("training");
  const reason = useReason();
  const [file, setFile] = useState<string | null>(null);
  const [target, setTarget] = useState<string | null>(null);
  const [chosenGoal, setGoal] = useState<"number" | "category" | null>(null);
  const [order, setOrder] = useState<string | null>(null);
  const [ignore, setIgnore] = useState<string[]>([]);
  const [given, setName] = useState<string | null>(null);
  const table = useTrainingTable(file);
  const start = useStartTraining();

  const columns = table.data?.columns ?? [];
  const column = columns.find((c) => c.name === target);
  const goal = chosenGoal ?? goalOf(column);
  const name = given ?? target ?? "";
  const others = columns.filter((c) => c.name !== target);
  const option = (c: (typeof columns)[number]) => ({
    value: c.name,
    label: c.name,
    hint: c.examples.join(" · "),
  });
  const days = others.filter((c) => c.date);

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        if (!file || !target) return;
        start.mutate(
          { name: name.trim(), file_id: file, target, goal, order, ignore },
          { onSuccess: (x) => onStarted(x.id) },
        );
      }}
    >
      <TableSelect
        label={t("form.table")}
        description={t("form.tableHelp")}
        value={file}
        onChange={(id) => {
          setFile(id);
          setTarget(null);
          setGoal(null);
          setOrder(null);
          setIgnore([]);
        }}
      />
      {file && table.isPending && (
        <p className="m-0 flex items-center gap-2 text-xs text-muted" role="status">
          <Loader size={14} aria-hidden="true" />
          {t("form.reading")}
        </p>
      )}
      {table.isError && <Alert color="red">{reason(table.error)}</Alert>}
      {columns.length > 0 && (
        <Select
          required
          label={t("form.target")}
          description={t("form.targetHelp")}
          placeholder={t("form.columnPlaceholder")}
          data={columns.map(option)}
          value={target}
          onChange={(v) => {
            setTarget(v);
            setGoal(null);
            setOrder((o) => (o === v ? null : o));
            setIgnore((i) => i.filter((c) => c !== v));
          }}
        />
      )}
      {target && (
        <>
          <div>
            <p className="m-0 text-sm font-medium" id="training-goal">
              {t("form.goal")}
            </p>
            <p className="m-0 mb-2 text-xs text-muted">{t(`form.goalHelp.${goal}`)}</p>
            <SegmentedControl
              aria-labelledby="training-goal"
              value={goal}
              onChange={(v) => setGoal(v === "number" ? "number" : "category")}
              data={[
                { value: "category", label: t("form.goals.category") },
                { value: "number", label: t("form.goals.number") },
              ]}
            />
          </div>
          {days.length > 0 && (
            <Select
              clearable
              label={t("form.order")}
              description={t("form.orderHelp")}
              placeholder={t("form.orderNone")}
              data={days.map(option)}
              value={order}
              onChange={setOrder}
            />
          )}
          <MultiSelect
            label={t("form.ignore")}
            description={t("form.ignoreHelp")}
            placeholder={t("form.columnPlaceholder")}
            data={others.map(option)}
            value={ignore}
            onChange={setIgnore}
          />
          <TextInput
            required
            maxLength={120}
            label={t("form.name")}
            value={name}
            onChange={(e) => setName(e.currentTarget.value)}
          />
        </>
      )}
      <p className="m-0 text-xs text-muted">{t("form.people")}</p>
      {start.isError && <Alert color="red">{reason(start.error)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          loading={start.isPending}
          disabled={!target || !name.trim()}
          reason={target ? t("form.needsName") : t("form.needsTarget")}
        >
          {t("form.start")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
