"use client";

import { useTranslations } from "next-intl";
import { URGENT, urgentRule, type Urgent } from "@bragnan/client/urgent";
import { useUrgentRule } from "@/lib/preferences";
import { Select } from "../Select";
import { Card } from "./ui";

/** Which of the person's requests stop while an urgent one works (ADR-0172). */
export function UrgentSettings() {
  const t = useTranslations("urgent.setting");
  const [said, setRule] = useUrgentRule();
  const rule = urgentRule(said);
  return (
    <Card id="urgent" title={t("title")} intro={t("about")}>
      <Select
        className="max-w-md"
        label={t("label")}
        description={t(`${rule}.about`)}
        value={rule}
        data={URGENT.map((value) => ({ value, label: t(`${value}.name`), hint: t(`${value}.about`) }))}
        onChange={(v) => v && setRule(v as Urgent)}
        allowDeselect={false}
      />
    </Card>
  );
}
