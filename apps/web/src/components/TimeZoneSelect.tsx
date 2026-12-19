"use client";

import { useLocale } from "next-intl";
import { useMemo } from "react";
import { timeZoneOptions } from "@/lib/timezones";
import { Select, type SelectProps } from "./Select";

/** The time zones, by city, with their offset today. */
export function TimeZoneSelect({
  value,
  onChange,
  ...props
}: Omit<SelectProps, "data" | "value" | "onChange" | "allowDeselect" | "clearable"> & {
  value: string;
  onChange: (tz: string) => void;
}) {
  const locale = useLocale();
  const data = useMemo(() => timeZoneOptions(value, locale), [value, locale]);
  return (
    <Select {...props} data={data} value={value} allowDeselect={false} onChange={(v) => v && onChange(v)} />
  );
}
