"use client";

import { useTranslations } from "next-intl";
import { useSkillLearning } from "@/lib/api";
import { LEARNING, useLearning } from "@/lib/preferences";
import { DisabledReason } from "../Explain";
import { Select } from "../Select";
import { Card, PanelSkeleton } from "./ui";

type Choice = (typeof LEARNING)[number];
type Mode = "off" | "propose" | "apply" | "all";

/** What Bragnan does with what it learns from this person's requests (ADR-0095). */
export function LearningSettings() {
  const t = useTranslations("skills.learning");
  const learning = useSkillLearning();
  const [choice, setChoice] = useLearning();
  if (!learning.data) return <PanelSkeleton rows={1} />;
  const instance = learning.data.instance as Mode;
  const off = instance === "off";
  const said = (value: Choice) => (value === "instance" ? t(`mode.${instance}`) : t(`setting.hint_${value}`));
  return (
    <Card id="learning" title={t("setting.title")} intro={t("setting.about")}>
      <DisabledReason reason={off ? t("setting.offHere") : null} className="block max-w-md">
        <Select
          label={t("setting.label")}
          description={off ? undefined : said(choice as Choice)}
          value={off ? "off" : choice}
          disabled={off}
          data={LEARNING.map((value) => ({
            value,
            label: t(`setting.value_${value}`),
            hint: said(value),
          }))}
          onChange={(v) => v && setChoice(v as Choice)}
          allowDeselect={false}
        />
      </DisabledReason>
    </Card>
  );
}
