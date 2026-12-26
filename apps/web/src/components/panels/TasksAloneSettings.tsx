"use client";

import { Button, Switch } from "@mantine/core";
import { IconChecklist } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCan, useOffered } from "@/lib/access";
import { useTasksAlone } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { Card } from "./ui";

/** Whether Bragnan begins by itself the tasks left to it (ADR-0163). Nothing to choose where it is off for all. */
export function TasksAloneSettings() {
  const t = useTranslations("tasksAlone");
  const offered = useOffered("tasks_alone");
  const allowed = useCan("automations");
  const [on, setOn] = useTasksAlone();
  const go = useUi((s) => s.go);
  const onboarding = useUi((s) => s.onboardingOpen);
  if (!offered || !allowed) return null;
  return (
    <Card id="tasks-alone" title={t("title")} intro={t("about")}>
      <div className="flex max-w-xl flex-col items-start gap-3">
        <Switch
          label={t("label")}
          description={t("help")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="tasks-alone-switch"
        />
        {!onboarding && (
          <Button
            size="xs"
            variant="default"
            leftSection={<IconChecklist size={14} aria-hidden="true" />}
            onClick={() => go({ panel: "tasks" })}
          >
            {t("open")}
          </Button>
        )}
      </div>
    </Card>
  );
}
