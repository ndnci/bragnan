/**
 * How much a request thinks before it answers (ADR-0170): what can be chosen for the model that would answer, and
 * the reason when it cannot. The server says what each model takes; this only presents its answer.
 */
import { modelKey, type KeptChoice, type NextModel } from "./modelChoice";

export type Thinking = "quick" | "deep";

export const THINKING: readonly Thinking[] = ["quick", "deep"];

/** What asking a model to think less or more would change. */
export interface CanThink {
  quick: boolean;
  deep: boolean;
}

/** The part of the answer of `/models/choice` this reads. */
export interface ThinkingChoice {
  models: readonly { provider_id: string; model: string; thinking?: CanThink | null }[];
  kept?: KeptChoice | null;
  thinking?: { allowed: boolean; usual?: CanThink | null };
}

/**
 * Why it cannot be chosen: an administrator turned it off, nothing is known of the model, it lets nothing be
 * chosen, or it already thinks as little, or as much, as it can.
 */
export type ThinkingOff = "loading" | "instance" | "unknown" | "fixed" | "least" | "most";

/** An instance from before this choice says nothing of it: it is not offered there. */
export function offersThinking(choice: ThinkingChoice | undefined): boolean {
  return !choice || choice.thinking !== undefined;
}

/** Why `how` cannot be chosen with the model that would answer; without `how`, why nothing can. */
export function thinkingOff(
  choice: ThinkingChoice | undefined,
  next: NextModel | null,
  how?: Thinking,
): ThinkingOff | null {
  if (!choice) return "loading";
  if (!choice.thinking?.allowed) return "instance";
  const chosen = next ?? (choice.kept && !choice.kept.refused ? choice.kept : null);
  const can = chosen
    ? choice.models.find((m) => modelKey(m) === modelKey(chosen))?.thinking
    : choice.thinking.usual;
  if (!can) return "unknown";
  if (!can.quick && !can.deep) return "fixed";
  if (!how || can[how]) return null;
  return how === "quick" ? "least" : "most";
}
