"use client";

import { SegmentedControl, TextInput } from "@mantine/core";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { ApiError } from "@bragnan/sdk";
import { CurrencySelect } from "@/components/CurrencySelect";
import { Notice } from "@/components/Notice";
import {
  useImportStatement,
  useLookAtStatement,
  type BankSource,
  type Statement,
  type StatementColumns,
} from "@/lib/api";
import { SubmitButton } from "../../Explain";
import { FormActions } from "../../FormModal";
import { Select } from "../../Select";
import { useNotify } from "../ui";
import { useBankErrors, useMoney } from "./words";

/** A first proposal by the language of the person, which they change: a table does not say its currency. */
const FIRST: Record<string, string> = { en: "USD", ja: "JPY", ko: "KRW", zh: "CNY", hi: "INR", tr: "TRY" };

const COLUMNS = ["who", "what"] as const;

/** What a statement says, before it is kept: for a table, the person corrects what each column is. */
export function StatementForm({
  file,
  statement: first,
  source,
  onClose,
}: {
  file: File;
  statement: Statement;
  /** An earlier statement, whose lines these ones join. */
  source?: BankSource;
  onClose: () => void;
}) {
  const t = useTranslations("bank.file");
  const tb = useTranslations("bank");
  const locale = useLocale();
  const notify = useNotify();
  const look = useLookAtStatement();
  const keep = useImportStatement();
  const errs = useBankErrors(keep.error);
  const { amount, day } = useMoney();
  const [said, setSaid] = useState(first);
  const [label, setLabel] = useState(source?.label ?? file.name.replace(/\.[a-z]{2,4}$/i, "").slice(0, 80));
  const [currency, setCurrency] = useState(FIRST[locale] ?? "EUR");
  const table = said.format === "table";
  const c: StatementColumns = said.columns ?? { date: 0, dates: "ymd" };
  const apart = c.out != null || c.in != null;
  const change = (next: Partial<StatementColumns>) =>
    look.mutate({ file, columns: { ...c, ...next } }, { onSuccess: setSaid, onError: notify.error });
  const options = said.titles.map((title, i) => ({
    value: String(i),
    label: title || t("column", { number: i + 1 }),
    hint: said.rows.map((r) => r[i]).find(Boolean),
  }));
  const column = (name: "date" | "amount" | "way" | "out" | "in" | "who" | "what", needed = false) => (
    <Select
      key={name}
      label={t(`columns.${name}`)}
      required={needed}
      allowDeselect={!needed}
      clearable={!needed}
      disabled={look.isPending}
      placeholder={needed ? undefined : t("noColumn")}
      value={c[name] == null ? null : String(c[name])}
      data={options}
      onChange={(v) => {
        if (v !== null || !needed) change({ [name]: v === null ? null : Number(v) });
      }}
    />
  );
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        keep.mutate(
          {
            file,
            label: label.trim(),
            source_id: source?.id,
            columns: table ? c : undefined,
            currency: table ? currency : undefined,
          },
          {
            onSuccess: () => {
              notify.saved(tb("fileRead", { count: said.count }));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t(table ? "tableIntro" : "intro")}</p>
      {table && (
        <fieldset className="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
          <legend className="mb-2 p-0 text-[13px] font-semibold">{t("columnsTitle")}</legend>
          <div className="grid gap-3 sm:grid-cols-2">
            {column("date", true)}
            <Select
              label={t("dates")}
              allowDeselect={false}
              disabled={look.isPending}
              value={c.dates}
              data={(["dmy", "mdy", "ymd"] as const).map((v) => ({ value: v, label: t(`orders.${v}`) }))}
              onChange={(v) => v && change({ dates: v as StatementColumns["dates"] })}
            />
          </div>
          <SegmentedControl
            aria-label={t("amounts")}
            disabled={look.isPending}
            value={apart ? "two" : "one"}
            data={[
              { value: "one", label: t("oneColumn") },
              { value: "two", label: t("twoColumns") },
            ]}
            onChange={(v) =>
              change(
                v === "two"
                  ? { amount: null, way: null, out: c.out ?? c.amount ?? 0, in: c.in ?? null }
                  : { amount: c.amount ?? c.out ?? c.in ?? 0, out: null, in: null },
              )
            }
          />
          <div className="grid gap-3 sm:grid-cols-2">
            {apart ? [column("out", true), column("in")] : [column("amount", true), column("way")]}
            {COLUMNS.map((name) => column(name))}
            <CurrencySelect
              label={t("currency")}
              description={t("currencyHint")}
              required
              inputWrapperOrder={["label", "input", "description", "error"]}
              value={currency}
              error={errs.currency}
              onChange={setCurrency}
            />
          </div>
        </fieldset>
      )}
      <section aria-labelledby="statement-lines" aria-busy={look.isPending}>
        <h4 id="statement-lines" className="m-0 mb-2 text-[13px] font-semibold">
          {t("understood", { count: said.count })}
        </h4>
        {said.count === 0 ? (
          <Notice tone="warn" role="status">
            {t("nothing")}
          </Notice>
        ) : (
          <ul className="m-0 flex list-none flex-col p-0">
            {said.lines.map((l, i) => (
              <li
                key={i}
                className="flex items-baseline justify-between gap-3 border-0 border-b border-solid border-line py-1.5 text-[13px] last:border-b-0"
              >
                <span className="min-w-0 truncate">
                  <span className="text-muted">{day(l.day)}</span>{" "}
                  {[l.who, l.what].filter(Boolean).join(" · ")}
                </span>
                <b className="shrink-0 font-medium tabular-nums">{amount(l.amount)}</b>
              </li>
            ))}
          </ul>
        )}
        {said.count > 0 && <p className="m-0 mt-2 text-xs text-muted">{t("check")}</p>}
      </section>
      {!source && (
        <TextInput
          label={tb("label")}
          description={tb("labelHint")}
          required
          maxLength={80}
          value={label}
          error={errs.label}
          onChange={(e) => setLabel(e.currentTarget.value)}
        />
      )}
      {errs.file && <Notice role="alert">{errs.file}</Notice>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          loading={keep.isPending}
          disabled={!said.count || look.isPending || (!source && !label.trim())}
        >
          {t("keep", { count: said.count })}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
