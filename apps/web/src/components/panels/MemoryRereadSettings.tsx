"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { MEMORY_DAILY, MEMORY_REREAD, useMemoryDaily, useMemoryReread } from "@/lib/preferences";
import { useCurrency } from "../run/RequestLimits";
import { Select } from "../Select";
import { Card } from "./ui";

type Choice = (typeof MEMORY_REREAD)[number];

/** What Bragnan does with what it finds when it reads the day again (ADR-0256), and what the memory may spend. */
export function MemoryRereadSettings() {
  const t = useTranslations("memory.reread");
  const format = useFormatter();
  const reread = useOffered("memory_reread");
  const tidy = useOffered("memory_tidy");
  const [choice, setChoice] = useMemoryReread();
  const [daily, setDaily] = useMemoryDaily();
  const currency = useCurrency();
  if (!reread && !tidy) return null;
  const amount = (hundredths: number) =>
    currency
      ? format.number(hundredths / 100, { style: "currency", currency, currencyDisplay: "narrowSymbol" })
      : format.number(hundredths / 100, { minimumFractionDigits: 2 });
  return (
    <Card id="memory-reread" title={t("title")} intro={t("about")}>
      <div className="flex max-w-md flex-col items-start gap-3">
        {reread && (
          <Select
            className="w-full"
            label={t("label")}
            description={t(`hint_${choice as Choice}`)}
            value={choice}
            data={MEMORY_REREAD.map((value) => ({
              value,
              label: t(`value_${value}`),
              hint: t(`hint_${value}`),
            }))}
            onChange={(v) => v && setChoice(v as Choice)}
            allowDeselect={false}
          />
        )}
        <Select
          className="w-full"
          label={t("daily")}
          description={t("dailyHint")}
          value={String(daily)}
          data={MEMORY_DAILY.map((n) => ({
            value: String(n),
            label: n === 0 ? t("daily_instance") : t("daily_amount", { amount: amount(n) }),
            hint: n === 0 ? t("daily_instanceHint") : undefined,
          }))}
          onChange={(v) => v && setDaily(Number(v))}
          allowDeselect={false}
        />
      </div>
    </Card>
  );
}
