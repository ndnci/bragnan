"use client";

import { thinkingOff } from "@bragnan/client/thinking";
import type { AdviceView, AdviceWay } from "@bragnan/client/views";
import {
  IconBulb,
  IconColumns3,
  IconRepeat,
  IconSearch,
  IconShieldCheck,
  IconTargetArrow,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCan, useOffered } from "@/lib/access";
import { useModelChoice } from "@/lib/api";
import { useUi } from "@/lib/store";
import { AdviceCard } from "../../AdviceCard";
import { choicePlace } from "../../composer/ModelPicker";
import { useCurrentWorkspace } from "../../WorkspaceIcon";
import { useAnswer } from "../context";
import { Line } from "./parts";

const signs: Record<AdviceWay, Icon> = {
  think: IconBulb,
  compare: IconColumns3,
  research: IconSearch,
  check: IconShieldCheck,
  automate: IconRepeat,
  goal: IconTargetArrow,
};

/** Whether `way` can be taken now: the model, the role or an administrator may have changed since it was written. */
function useOpen(way: AdviceWay): boolean {
  const choice = useModelChoice(choicePlace(useCurrentWorkspace()), way === "think").data;
  const compares = useOffered("compare_models");
  const researches = useCan("deep_research");
  const checks = useOffered("self_check");
  const automates = useCan("automations");
  const goals = useOffered("goals");
  if (way === "think") return thinkingOff(choice, null, "deep") === null;
  return {
    compare: compares,
    research: researches,
    check: checks,
    automate: automates,
    goal: goals && automates,
  }[way];
}

/**
 * A better way to go on, which the person may not know of (ADR-0230). Their press asks a next message with it: the
 * same request made again would do twice what it did.
 */
export function Advice({ way, why }: AdviceView) {
  const t = useTranslations("advice");
  const { ask, asking, id, over } = useAnswer();
  const open = useOpen(way);
  const openCompare = useUi((s) => s.openCompare);
  // Read only, or already followed by something else: there is nothing left to choose.
  if (!ask || over || !open) return null;
  const go = () => {
    if (way === "compare") return openCompare(id);
    if (way === "think") return ask(t("think.message"), { thinking: "deep" });
    if (way === "research") return ask(t("research.message"), { research: true });
    if (way === "check") return ask(t("check.message"), { check: true });
    ask(t(way === "goal" ? "goal.message" : "automate.message"));
  };
  return (
    <AdviceCard
      note={`${id}-advice`}
      sign={signs[way]}
      action={t(`${way}.action`)}
      about={t(`${way}.about`)}
      busy={asking}
      onGo={go}
      testid="advice"
      className="view"
    >
      <Line>{why}</Line>
    </AdviceCard>
  );
}
