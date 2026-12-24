import { stagesOf as stages, type Progress, type Stage as AnyStage } from "@bragnan/client/stages";
import { subjectOf, type Subject } from "@bragnan/client/tools";
import type { RunStep } from "./runStream";

export { currentStage, doing, PLAN_ICONS, type PlanIcon, type StageState } from "@bragnan/client/stages";

/** One of the steps a request goes through, its actions grouped by the subjects of the tools. */
export type Stage = AnyStage<RunStep, Subject>;

/** It looked at the screen of one of the person's computers, or did something there (ADR-0147). */
export const lookedAtScreen = (steps: RunStep[]) => 
  steps.some((s) => s.tool === "computer_look" || s.tool === "computer_act");

/** What a request goes through (packages/client/src/stages.ts). */
export const stagesOf = (view: Progress<RunStep>): Stage[] => stages(view, subjectOf);
