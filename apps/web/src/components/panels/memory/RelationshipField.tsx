"use client";

import { Autocomplete } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { RELATIONSHIPS, relationshipLabel, relationshipValue } from "@/lib/relationship";

/** A list to choose from, where other words can still be typed ("godmother of my son"). */
export function RelationshipField({
  value,
  onChange,
  error,
}: {
  value: string;
  onChange: (value: string) => void;
  error?: ReactNode;
}) {
  const t = useTranslations("memory.people");
  const tr = useTranslations("memory.people.relationships");
  const [text, setText] = useState(() => relationshipLabel(value, tr));
  return (
    <Autocomplete
      size="xs"
      label={t("relationship")}
      placeholder={t("relationshipHint")}
      data={RELATIONSHIPS.map((r) => tr(r))}
      maxDropdownHeight={220}
      maxLength={100}
      value={text}
      error={error}
      onChange={(next) => {
        setText(next);
        onChange(relationshipValue(next, tr));
      }}
    />
  );
}
