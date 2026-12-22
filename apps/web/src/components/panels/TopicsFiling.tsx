"use client";

import { useTranslations } from "next-intl";
import { useFiling } from "@/lib/api";
import { TOPIC_FILING, useTopicFiling } from "@/lib/preferences";
import { Select } from "../Select";
import { Card, PanelSkeleton } from "./ui";

type Choice = (typeof TOPIC_FILING)[number];

/** Whether this person's requests go to the right topic by themselves (ADR-0116). */
export function TopicsFiling() {
  const t = useTranslations("memory.filing");
  const filing = useFiling();
  const [choice, setChoice] = useTopicFiling();
  if (!filing.data) return <PanelSkeleton rows={1} />;
  const said = (value: Choice) =>
    t(`hint_${value === "instance" ? (filing.data.instance as Exclude<Choice, "instance">) : value}`);
  return (
    <Card id="topics" title={t("title")} intro={t("about")}>
      <Select
        className="max-w-md"
        label={t("label")}
        description={said(choice as Choice)}
        value={choice}
        data={TOPIC_FILING.map((value) => ({ value, label: t(`value_${value}`), hint: said(value) }))}
        onChange={(v) => v && setChoice(v as Choice)}
        allowDeselect={false}
      />
    </Card>
  );
}
