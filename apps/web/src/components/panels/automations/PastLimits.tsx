"use client";

import { Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";

/**
 * Whether what runs by itself goes on past the limits the instance sets for one request (ADR-0244): on unless
 * turned off, since nobody is there to give it more. As often as the administrators allow, within the budgets.
 */
export function PastLimits({
  on,
  onChange,
  busy = false,
  size = "sm",
}: {
  on: boolean;
  onChange: (on: boolean) => void;
  busy?: boolean;
  size?: string;
}) {
  const t = useTranslations("automations.pastLimits");
  const most = useMe().data?.go_on_alone_most ?? 0;
  return (
    <Switch
      size={size}
      color="accent"
      label={t("label")}
      description={most === 0 ? t("forbidden") : t("help", { count: most })}
      checked={on && most > 0}
      disabled={busy || most === 0}
      onChange={(e) => onChange(e.currentTarget.checked)}
      data-reason-shown
      data-testid="past-limits"
    />
  );
}
