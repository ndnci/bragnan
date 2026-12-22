"use client";

import { TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";

export type PersonName = { first: string; last: string };

/** The first name, by which the assistant calls the person, and the last one, for who wants to give it. */
export function NameFields({
  name,
  onChange,
  errors,
}: {
  name: PersonName;
  onChange: (name: PersonName) => void;
  errors: Record<string, string>;
}) {
  const t = useTranslations("settings");
  return (
    <div className="grid items-start gap-3 sm:grid-cols-2">
      <TextInput
        label={t("firstName")}
        value={name.first}
        onChange={(e) => onChange({ ...name, first: e.currentTarget.value })}
        error={errors.first_name}
        required
        autoComplete="given-name"
      />
      <TextInput
        label={t("lastName")}
        placeholder={t("lastNameOptional")}
        value={name.last}
        onChange={(e) => onChange({ ...name, last: e.currentTarget.value })}
        error={errors.last_name}
        autoComplete="family-name"
      />
    </div>
  );
}
