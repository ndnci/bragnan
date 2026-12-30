"use client";

import { stateOf, type Goal, type GoalStands } from "@bragnan/client/goals";
import type { Schemas } from "@bragnan/sdk";
import { IconTargetArrow } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { confirmAction } from "@/components/Confirm";
import { useChangeGoal } from "@/lib/api";
import { InfoBadge } from "../Explain";
import { useNotify } from "../panels/ui";

const COLORS = {
  waiting: "accent",
  working: "accent",
  checking: "accent",
  asking: "yellow",
  paused: "yellow",
  reached: "green",
  stopped: "gray",
} as const satisfies Record<GoalStands, string>;

export function GoalBadge({ goal }: { goal: Goal }) {
  const t = useTranslations("goals");
  const state = stateOf(goal);
  return (
    <InfoBadge
      className="shrink-0"
      info={t(`about.${state}`)}
      size="xs"
      variant="light"
      color={COLORS[state]}
      leftSection={<IconTargetArrow size={10} />}
    >
      {t(`states.${state}`)}
    </InfoBadge>
  );
}

/** What a person can do with a goal, here and under its answers. */
export function useGoalActions(goal: Goal) {
  const t = useTranslations("goals");
  const notify = useNotify();
  const change = useChangeGoal();
  const act = (action: Schemas["GoalAction"]) =>
    change.mutate({ id: goal.id, action }, { onError: notify.error });
  return {
    busy: change.isPending ? change.variables?.action : undefined,
    pause: () => act("pause"),
    resume: () => act("resume"),
    stop: async () => {
      if (await confirmAction({ message: t("stopConfirm"), confirmLabel: t("stop") })) act("stop");
    },
  };
}
