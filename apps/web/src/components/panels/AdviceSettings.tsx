"use client";

import { Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { useAdvice } from "@/lib/preferences";
import { Card } from "./ui";

/** Whether Bragnan proposes what the person could have chosen (ADR-0230). Not there when the instance never does. */
export function AdviceSettings() {
  const t = useTranslations("advice.setting");
  const [on, setOn] = useAdvice();
  if (!useOffered("advice")) return null;
  return (
    <Card id="advice" title={t("title")} intro={t("about")}>
      <Switch label={t("label")} checked={on} onChange={(e) => setOn(e.currentTarget.checked)} />
    </Card>
  );
}
