"use client";

import { useTranslations } from "next-intl";
import { useSkillPublications, type Skill } from "@/lib/api";
import { useSkillText } from "@/lib/skills";
import { useRelativeTime } from "@/lib/time";
import { InfoBadge } from "../../Explain";
import { PublicationBadge } from "./PublishSkill";

/** Skills to open, one per line. `learned`: with what Bragnan changed, and how often each is followed. */
export function SkillList({
  skills,
  label,
  onOpen,
  learned,
}: {
  skills: Skill[];
  label: string;
  onOpen: (id: string) => void;
  learned?: boolean;
}) {
  const t = useTranslations("skills");
  const text = useSkillText();
  const ago = useRelativeTime();
  const sent = useSkillPublications();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {skills.map((s) => {
        const { title, description } = text(s);
        const publication = sent.data?.items.find((p) => p.skill_id === s.id);
        const said = (learned && (s.proposal?.reason ?? s.change_reason)) || description;
        return (
          <li key={s.id}>
            <button
              type="button"
              onClick={() => onOpen(s.id)}
              className="flex w-full cursor-pointer flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-line bg-surface px-3 py-2 text-start"
            >
              <span className="min-w-0 flex-[1_1_220px]">
                <span className="block text-sm">{title}</span>
                <span className={`block text-xs text-muted ${learned ? "line-clamp-3" : "truncate"}`}>
                  {said}
                </span>
                {learned && (
                  <span className="mt-1 block text-xs text-muted">
                    {t("learning.line", { count: s.uses.count, when: ago(s.changed_at) })}
                  </span>
                )}
              </span>
              <span className="flex flex-wrap items-center gap-1">
                {s.status === "review" && (
                  <InfoBadge info={t("statusInfo.review")} size="xs" variant="light" color="yellow">
                    {t("status.review")}
                  </InfoBadge>
                )}
                {s.proposal && (
                  <InfoBadge info={t("learning.proposedInfo")} size="xs" variant="light" color="yellow">
                    {t("learning.proposed")}
                  </InfoBadge>
                )}
                {s.status === "disabled" && (
                  <InfoBadge info={t("statusInfo.disabled")} size="xs" variant="light" color="gray">
                    {t("status.disabled")}
                  </InfoBadge>
                )}
                <ShippedBadges skill={s} />
                {publication && <PublicationBadge publication={publication} />}
                {s.source !== "user" && s.source !== "bragnan" && (
                  <InfoBadge info={t(`sourceInfo.${s.source}`)} size="xs" variant="light" color="accent">
                    {t(`source.${s.source}`)}
                  </InfoBadge>
                )}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Where a skill that came with Bragnan stands, once it is no longer simply kept up to date. */
function ShippedBadges({ skill }: { skill: Skill }) {
  const t = useTranslations("skills.shippedState");
  const s = skill.shipped;
  if (!s) return null;
  const state = s.retired ? "retired" : s.update ? "update" : s.edited ? "edited" : null;
  if (!state) return null;
  return (
    <InfoBadge
      info={t(`${state}Info`)}
      size="xs"
      variant="light"
      color={state === "update" ? "accent" : "gray"}
    >
      {t(state)}
    </InfoBadge>
  );
}
