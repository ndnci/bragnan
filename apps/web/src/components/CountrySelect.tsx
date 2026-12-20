"use client";

import { useLocale } from "next-intl";
import { useMemo } from "react";
import { countryOptions } from "@/lib/reference";
import { Select, type SelectProps } from "./Select";

/** The countries and territories (ISO 3166-1), by name or code; it can be left empty. */
export function CountrySelect({
  value,
  onChange,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable"> & {
  value: string;
  onChange: (code: string) => void;
}) {
  const locale = useLocale();
  const data = useMemo(() => countryOptions(value || null, locale), [value, locale]);
  return (
    <Select {...props} data={data} value={value || null} clearable onChange={(v) => onChange(v ?? "")} />
  );
}
