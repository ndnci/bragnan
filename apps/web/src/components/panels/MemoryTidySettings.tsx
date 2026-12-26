"use client";

import { Button } from "@mantine/core";
import { IconBrain } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { MEMORY_TIDY, useMemoryTidy } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { Select } from "../Select";
import { Card } from "./ui";

type Choice = (typeof MEMORY_TIDY)[number];

/** What Bragnan does when it looks over the memory (ADR-0191). Nothing to choose where it is off for all. */
export function MemoryTidySettings() {
  const t = useTranslations("memory.tidySetting");
  const offered = useOffered("memory_tidy");
  const [choice, setChoice] = useMemoryTidy();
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
