"use client";

import { NumberInput } from "@mantine/core";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { utc } from "@bragnan/client/calendar";
import { converted, MOST_AMOUNT, MOST_INTO, USUAL_AMOUNT, type TileConfig } from "@bragnan/client/pages";
import type { Schemas } from "@bragnan/sdk";
import { useCurrencyRates } from "@/lib/api";
import type { Page } from "@/lib/pages";
import { ratedOptions } from "@/lib/reference";
import { TileSkeleton } from "./Waiting";
import { MultiSelect, Select } from "../Select";
import { usePageData } from "./data";
import { FollowField } from "./FollowFields";
import { Failed } from "./parts";

/** An amount in other currencies, with the rates of the European Central Bank. */
export function CurrenciesTile({ config }: { config: TileConfig }) {
  const rates = useCurrencyRates();
  if (rates.isError && !rates.data) return <Failed error={rates.error} />;
  if (!rates.data) return <TileSkeleton kind="currencies" />;
  return <Currencies config={config} rates={rates.data} />;
}

export function Currencies({ config, rates }: { config: TileConfig; rates: Schemas["CurrencyRates"] }) {
  const t = useTranslations("pages.rates");
  const format = useFormatter();
  const locale = useLocale();
  const { values, change } = usePageData();
  const { currency = "EUR", into = [] } = config;
  // Tried out in the widget: the page keeps what its settings say.
  const [typed, setTyped] = useState<number | null>(null);
  const [from, setFrom] = useState(currency);
  const all = [currency, ...into];
  const source = all.includes(from) ? from : currency;
  const shared = values.find((v) => v.name === config.amount_value);
  const followed = typeof shared?.value === "number" ? shared.value : null;
  const amount = typed ?? followed ?? config.amount ?? USUAL_AMOUNT;
  const say = (n: number, code: string) => format.number(n, { style: "currency", currency: code });
  const { names, options } = useMemo(() => ratedOptions(locale), [locale]);
  const type = (n: number | string) => {
    if (typeof n !== "number") return;
    // Of the data that others follow: they all change.
    if (shared?.id && change && !shared.source && shared.access !== "see") {
      change(shared.id, n);
      setTyped(null);
    } else setTyped(n);
  };
  return (
    <div className="flex h-full flex-col gap-3">
      <div className="flex items-end gap-2">
        <NumberInput
          className="min-w-0 flex-1"
          label={t("amount")}
          min={0}
          max={MOST_AMOUNT}
          decimalScale={2}
          hideControls
          inputMode="decimal"
          value={amount}
          onChange={type}
        />
        <Select
          className="w-[45%] shrink-0"
          aria-label={t("from")}
          allowDeselect={false}
          value={source}
          data={options.filter((o) => all.includes(o.value))}
          onChange={(code) => code && setFrom(code)}
        />
      </div>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-live="polite">
        {all
          .filter((code) => code !== source)
          .map((code) => {
            const worth = converted(amount, source, code, rates.per_euro);
            return (
              <li key={code} className="flex items-baseline justify-between gap-3">
                <span className="min-w-0 truncate text-sm text-muted">{names.get(code)}</span>
                <span className="shrink-0 text-[17px] font-medium tabular-nums" dir="auto">
                  {worth === null ? "–" : say(worth, code)}
                </span>
              </li>
            );
          })}
      </ul>
      <a
        className="mt-auto self-end text-[10.5px] text-muted"
        href="https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/"
        target="_blank"
        rel="noopener noreferrer"
      >
        {t("source", { day: format.dateTime(utc(rates.day), { dateStyle: "medium", timeZone: "UTC" }) })}
      </a>
    </div>
  );
}

/** Which amount, and in which currencies. */
export function CurrencyFields({
  page,
  config,
  errors,
  onChange,
}: {
  page: Page;
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.rates");
  const locale = useLocale();
  const { currency = "EUR", into = [] } = config;
  const { options } = useMemo(() => ratedOptions(locale), [locale]);
  return (
    <>
      <FollowField
        page={page}
        kind="number"
        name={config.amount_value}
        error={errors.amount_value}
        onChange={(name) =>
          onChange({ currency, into, ...(name === undefined ? {} : { amount_value: name }) })
        }
      >
        <NumberInput
          label={t("amount")}
          description={t("amountAbout")}
          min={0}
          max={MOST_AMOUNT}
          decimalScale={2}
          value={config.amount ?? USUAL_AMOUNT}
          error={errors.amount}
          onChange={(n) => onChange({ currency, into, ...(typeof n === "number" && { amount: n }) })}
        />
      </FollowField>
      <Select
        label={t("from")}
        allowDeselect={false}
        value={currency}
        error={errors.currency}
        data={options}
        onChange={(code) =>
          code && onChange({ ...config, currency: code, into: into.filter((c) => c !== code) })
        }
      />
      <MultiSelect
        label={t("into")}
        description={t("intoAbout")}
        placeholder={into.length === 0 ? t("intoChoose") : undefined}
        required
        maxValues={MOST_INTO}
        value={into}
        error={errors.into}
        data={options.filter((o) => o.value !== currency)}
        onChange={(codes) => onChange({ ...config, into: codes })}
      />
    </>
  );
}
