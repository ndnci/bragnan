"use client";

import { Button } from "@mantine/core";
import { IconBrain } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { MEMORY_TIDY, MEMORY_TIDY_EVERY, useMemoryTidy, useMemoryTidyEvery } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { Select } from "../Select";
import { Card } from "./ui";

type Choice = (typeof MEMORY_TIDY)[number];
type Every = (typeof MEMORY_TIDY_EVERY)[number];

/** What Bragnan does when it looks over the memory (ADR-0191). Nothing to choose where it is off for all. */
export function MemoryTidySettings() {
  const t = useTranslations("memory.tidySetting");
  const offered = useOffered("memory_tidy");
  const [choice, setChoice] = useMemoryTidy();
  const [every, setEvery] = useMemoryTidyEvery();
  const openPanel = useUi((s) => s.openPanel);
  const onboarding = useUi((s) => s.onboardingOpen);
  if (!offered) return null;
  return (
    <Card id="memory-tidy" title={t("title")} intro={t("about")}>
      <div className="flex max-w-md flex-col items-start gap-3">
        <Select
          className="w-full"
          label={t("label")}
          description={t(`hint_${choice as Choice}`)}
          value={choice}
          data={MEMORY_TIDY.map((value) => ({
            value,
            label: t(`value_${value}`),
            hint: t(`hint_${value}`),
          }))}
          onChange={(v) => v && setChoice(v as Choice)}
          allowDeselect={false}
        />
        {choice !== "off" && (
          <Select
            className="w-full"
            label={t("every")}
            value={every}
            data={MEMORY_TIDY_EVERY.map((value) => ({ value, label: t(`every_${value}`) }))}
            onChange={(v) => v && setEvery(v as Every)}
            allowDeselect={false}
          />
        )}
        {!onboarding && (
          <Button
            size="xs"
            variant="default"
            leftSection={<IconBrain size={14} aria-hidden="true" />}
            onClick={() => openPanel("memory")}
          >
            {t("open")}
          </Button>
        )}
      </div>
    </Card>
  );
}
