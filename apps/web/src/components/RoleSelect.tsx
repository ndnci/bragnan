"use client";

import type { Schemas } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useRoleDescription, useRoleName } from "@/lib/access";
import { Select } from "./Select";

type Role = Schemas["Role"];

/** The roles of the instance, each with what it is for; one that allows more than one's own is off. */
export function RoleSelect({
  roles,
  value,
  onChange,
  ...field
}: {
  roles: Role[];
  value: string | null;
  onChange: (id: string) => void;
  label: string;
  description?: string;
  error?: string;
}) {
  const t = useTranslations("roles");
  const name = useRoleName();
  const description = useRoleDescription();
  const items = (own: boolean) =>
    roles
      .filter((r) => !r.key === own)
      .map((r) => ({
        value: r.id,
        label: name(r),
        hint: r.givable ? description(r) : t("aboveYours"),
        disabled: !r.givable,
      }));
  return (
    <Select
      {...field}
      value={value}
      allowDeselect={false}
      onChange={(v) => v && onChange(v)}
      data={[
        { group: t("provided"), items: items(false) },
        ...(items(true).length ? [{ group: t("own"), items: items(true) }] : []),
      ]}
    />
  );
}
