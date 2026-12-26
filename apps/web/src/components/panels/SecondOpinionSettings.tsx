"use client";

import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { SECOND_OPINION, useSecondOpinion } from "@/lib/preferences";
import { Select } from "../Select";
import { Card } from "./ui";

type Choice = (typeof SECOND_OPINION)[number];

/** Where an action that nobody is asked about is looked at once more (ADR-0195). Nothing to choose where it is off for all. */
export function SecondOpinionSettings() {
  const t = useTranslations("secondOpinion");
  const offered = useOffered("second_opinion");
  const [choice, setChoice] = useSecondOpinion();
  if (!offered) return null;
  return (
    <Card id="second-opinion" title={t("title")} intro={t("about")}>
      <Select
        className="max-w-md"
        label={t("label")}
        description={t(`hint_${choice as Choice}`)}
        value={choice}
        data={SECOND_OPINION.map((value) => ({
          value,
          label: t(`value_${value}`),
          hint: t(`hint_${value}`),
        }))}
        onChange={(v) => v && setChoice(v as Choice)}
        allowDeselect={false}
      />
    </Card>
  );
}
