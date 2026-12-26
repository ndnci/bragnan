"use client";

import type { Schemas } from "@bragnan/sdk";
import { IconTargetArrow } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { confirmAction } from "@/components/Confirm";
import { useChangeGoal } from "@/lib/api";
import { InfoBadge } from "../Explain";
import { useNotify } from "../panels/ui";

export type Goal = Schemas["Goal"];

/** Why a goal is on hold or waits, for those that have words of their own (`crates/agent/src/goals.rs`). */
const WHY = ["day_limit", "budget", "you", "turns", "needs_person", "failed", "unchecked", "role"] as const;

const COLORS = {
  waiting: "accent",
  working: "accent",
  checking: "accent",
  asking: "yellow",
  paused: "yellow",
  reached: "green",
  stopped: "gray",
} as const;

/** Whether nothing more comes of it. */
export function isOver(g: Goal) {
  return g.state === "reached" || g.state === "stopped";
}

/** Where it stands: a turn under way may wait for an answer of the person. */
export function stateOf(g: Goal): keyof typeof COLORS {
  return g.state === "working" && g.run_status === "waiting_user" ? "asking" : g.state;
}

/** The request of its last turn that is still there. */
export function lastRun(g: Goal): string | undefined {
  return g.done.findLast((d) => d.run_id)?.run_id ?? undefined;
}

export function whyOf(g: Goal) {
  return isOver(g) ? undefined : WHY.find((w) => w === g.reason);
}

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
