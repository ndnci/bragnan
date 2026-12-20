"use client";

import { useLocale, useTranslations } from "next-intl";
import { useMemo } from "react";
import { currencyOptions } from "@/lib/reference";
import { Select, type SelectProps } from "./Select";

/** The currencies in use (ISO 4217), by name, code or sign. */
export function CurrencySelect({
  value,
  onChange,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable"> & {
  value: string;
  onChange: (code: string) => void;
}) {
  const t = useTranslations("common.currencies");
  const locale = useLocale();
  const data = useMemo(
    () => currencyOptions(value || null, locale, { common: t("common"), others: t("others") }),
    [value, locale, t],
  );
  return (
    <Select
      {...props}
      data={data}
      value={value || null}
      allowDeselect={false}
      onChange={(v) => v && onChange(v)}
    />
  );
}
