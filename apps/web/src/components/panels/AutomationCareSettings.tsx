"use client";

import { Button, Switch } from "@mantine/core";
import { IconSettingsAutomation } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCan, useOffered } from "@/lib/access";
import { useAutomationCare } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { Card } from "./ui";

/** Whether Bragnan looks after the automations (ADR-0194). Nothing to choose where it is off for all. */
export function AutomationCareSettings() {
  const t = useTranslations("automationCare");
  const offered = useOffered("automation_care");
  const allowed = useCan("automations");
  const [on, setOn] = useAutomationCare();
  const go = useUi((s) => s.go);
  const onboarding = useUi((s) => s.onboardingOpen);
  if (!offered || !allowed) return null;
  return (
    <Card id="automation-care" title={t("title")} intro={t("about")}>
      <div className="flex max-w-xl flex-col items-start gap-3">
        <Switch
          label={t("label")}
          description={t("help")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="automation-care-switch"
        />
        {!onboarding && (
          <Button
            size="xs"
            variant="default"
            leftSection={<IconSettingsAutomation size={14} aria-hidden="true" />}
            onClick={() => go({ panel: "automations" })}
          >
            {t("open")}
          </Button>
        )}
      </div>
    </Card>
  );
}
