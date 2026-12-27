"use client";

import { useLocale } from "next-intl";
import { useMemo } from "react";
import { languageOptions } from "@/lib/reference";
import { Select, type SelectProps } from "./Select";

/** Every language people speak (ISO 639-1), found by its own name too. That of the app is `LanguageSelect`. */
export function SpokenLanguageSelect({
  value,
  onChange,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable"> & {
  value: string;
  onChange: (code: string) => void;
}) {
  const locale = useLocale();
  const data = useMemo(() => languageOptions(locale), [locale]);
  return (
    <Select
      {...props}
      data={data}
      value={value}
      allowDeselect={false}
      onChange={(code) => code && onChange(code)}
    />
  );
}
