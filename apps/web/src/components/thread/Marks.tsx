"use client";

import { Tooltip } from "@mantine/core";
import {
  IconBolt,
  IconBulb,
  IconRocket,
  IconRun,
  IconShieldCheck,
  IconTargetArrow,
  IconTelescope,
} from "@tabler/icons-react";
import { marksOf, type Mark } from "@bragnan/client/requestLimits";
import { useTranslations } from "next-intl";
import { useRequest } from "@/lib/api";

const ICONS = {
  urgent: IconBolt,
  goal: IconTargetArrow,
  fast: IconRun,
  research: IconTelescope,
  researchByAgent: IconTelescope,
  check: IconShieldCheck,
  deep: IconBulb,
  quick: IconRocket,
} satisfies Record<Mark, unknown>;

/** What a request works with, above its question: what the person chose for it, and the deep research Bragnan turned on. */
export function Marks({ runId }: { runId: string }) {
  const t = useTranslations("marks");
  const tc = useTranslations("composer");
  const tl = useTranslations("requestLimits.chip");
  const tk = useTranslations("thinking");
  const tu = useTranslations("urgent");
  const tv = useTranslations("selfCheck");
  const tg = useTranslations("asGoal");
  const tf = useTranslations("fast");
  const run = useRequest(runId).data;
  const marks = run ? marksOf(run) : [];
  if (!run || marks.length === 0) return null;
  const why = run.research_reason;
  const words: Record<Mark, [string, string]> = {
    urgent: [tu("title"), tu("hint.all")],
    goal: [tg("title"), tg("hint")],
    fast: [tf("title"), tf("about")],
    research: [tl("research"), tc("researchHint")],
    researchByAgent: [t("byBragnan"), why ? t("reason", { reason: why }) : tc("researchHint")],
    check: [tv("title"), tv("hint")],
    deep: [tk("deep.chip"), tk("deep.about")],
    quick: [tk("quick.chip"), tk("quick.about")],
  };
  return (
    <ul className="asked-marks" aria-label={t("label")} data-testid="marks">
      {marks.map((mark) => {
        const Icon = ICONS[mark];
        const [name, about] = words[mark];
        return (
          <li key={mark}>
            <Tooltip label={about} multiline maw={280} events={{ hover: true, focus: true, touch: true }}>
              <span tabIndex={0} data-mark={mark}>
                <Icon size={13} stroke={1.8} aria-hidden="true" />
                {name}
                <span className="sr-only">: {about}</span>
              </span>
            </Tooltip>
          </li>
        );
      })}
    </ul>
  );
}
