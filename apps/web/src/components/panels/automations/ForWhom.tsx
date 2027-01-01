"use client";

import { IconUser } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { useMe } from "@/lib/api";
import { WorkspaceIcon, useWorkspaceLabel } from "../../WorkspaceIcon";
import { Select } from "../../Select";

const ME = "me";

/** Who an automation answers: the person alone, or everybody in a shared space where they write (ADR-0271). */
export function ForWhom({
  space,
  onChange,
  error,
}: {
  space: string | null;
  onChange: (space: string | null) => void;
  error?: string;
}) {
  const t = useTranslations("automations.forWhom");
  const label = useWorkspaceLabel();
  const offered = useOffered("space_threads");
  const spaces = (useMe().data?.workspaces ?? []).filter(
    (w) => w.kind !== "personal" && (w.role !== "viewer" || w.id === space),
  );
  if (!space && (!offered || spaces.length === 0)) return null;
  return (
    <Select
      size="xs"
      label={t("label")}
      description={space ? t("spaceAbout") : undefined}
      data={[
        { value: ME, label: t("me"), hint: t("meHint"), icon: <IconUser size={16} aria-hidden="true" /> },
        ...spaces.map((w) => ({
          value: w.id,
          label: t("space", { name: label(w) }),
          hint: t("spaceHint"),
          icon: <WorkspaceIcon workspace={w} size={16} />,
        })),
      ]}
      value={space ?? ME}
      allowDeselect={false}
      error={error}
      onChange={(v) => onChange(v === ME ? null : v)}
    />
  );
}
