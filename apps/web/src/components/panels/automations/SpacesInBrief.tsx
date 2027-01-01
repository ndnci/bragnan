"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useMe, type MorningBrief } from "@/lib/api";
import { useOffered } from "@/lib/access";
import { MultiSelect, Select } from "../../Select";
import { useWorkspaceLabel } from "../../WorkspaceIcon";

export type SpacesChoice = Pick<MorningBrief, "spaces" | "space_ids">;

const CHOICES = ["all", "only", "none"] as const;

/** What the brief had before the server knew of spaces, or before there is one. */
export const spacesOf = (brief: MorningBrief | null): SpacesChoice => ({
  spaces: (brief?.spaces as MorningBrief["spaces"] | undefined) ?? "all",
  space_ids: (brief?.space_ids as string[] | undefined) ?? [],
});

/**
 * The shared spaces whose automations the brief tells (ADR-0274): their answers are already written, for everybody there, and come in
 * the brief of each member who wants it. Nothing for somebody who shares no space.
 */
export function SpacesInBrief({
  brief,
  gathers,
  value,
  onChange,
  error,
}: {
  brief: MorningBrief | null;
  gathers: MorningBrief["gathers"];
  value: SpacesChoice;
  onChange: (value: SpacesChoice) => void;
  error?: string;
}) {
  const t = useTranslations("brief.spaces");
  const tv = useTranslations("views");
  const format = useFormatter();
  const label = useWorkspaceLabel();
  const offered = useOffered("space_threads");
  const shared = useMe().data?.workspaces.filter((w) => w.kind !== "personal") ?? [];
  if (!offered || shared.length === 0) return null;
  const from = (brief?.from_spaces as MorningBrief["from_spaces"] | undefined) ?? [];
  const names = (stands: "told" | "after") =>
    from.filter((a) => a.stands === stands).map((a) => t("one", { name: a.name, space: a.space }));
  const told = names("told");
  const after = names("after");
  const byHand = gathers === "chosen";
  return (
    <>
      <Select
        label={t("label")}
        description={byHand ? t("byHand") : t("hint")}
        disabled={byHand}
        data-reason-shown
        data={CHOICES.map((c) => ({ value: c, label: t(`${c}.name`), hint: t(`${c}.about`) }))}
        value={value.spaces}
        allowDeselect={false}
        onChange={(v) => v && onChange({ ...value, spaces: v as SpacesChoice["spaces"] })}
      />
      {value.spaces === "only" && !byHand && (
        <MultiSelect
          label={t("which")}
          required
          data={shared.map((w) => ({ value: w.id, label: label(w) }))}
          value={value.space_ids}
          placeholder={tv("choose")}
          error={error}
          onChange={(space_ids) => onChange({ ...value, space_ids })}
        />
      )}
      {told.length > 0 && (
        <p className="words m-0 text-xs text-muted" data-testid="spaces-in-brief">
          {t("now", { names: format.list(told) })}
        </p>
      )}
      {after.length > 0 && (
        <p className="words m-0 text-xs text-muted" data-testid="spaces-after-brief">
          {t("after", { names: format.list(after) })}
        </p>
      )}
    </>
  );
}
