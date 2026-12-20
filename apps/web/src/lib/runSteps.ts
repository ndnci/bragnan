import { stagesOf as stages, type Progress, type Stage as AnyStage } from "@bragnan/client/stages";
import type { RunStep } from "./runStream";
import { subjectOfTool, type ToolGroup } from "./tools";

export { currentStage, doing, PLAN_ICONS, type PlanIcon, type StageState } from "@bragnan/client/stages";

type Subject = ToolGroup | "installed" | "helper";
/** One of the steps a request goes through, its actions grouped by the subjects of the tools. */
export type Stage = AnyStage<RunStep, Subject>;

const subject = (step: RunStep): Subject =>
  step.kind === "tool" ? (subjectOfTool(step.tool) ?? "installed") : "helper";

/** What a request goes through (packages/client/src/stages.ts). */
export const stagesOf = (view: Progress<RunStep>): Stage[] => stages(view, subject);
