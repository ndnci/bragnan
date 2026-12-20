import type { Schemas } from "@bragnan/sdk";
import { currentStage, type PlanStep, type Progress, type Stage } from "./stages";

/**
 * The cards of the requests (ADR-0094), one per topic: what the web's column and the phone's sheet
 * say of them.
 */
export type RequestCard = Schemas["RequestCard"];

/** Where a card is at, as the server says it. */
export const CARD_STATES = [
  "queued",
  "running",
  "waiting",
  "paused",
  "blocked",
  "stopped",
  "unread",
  "done",
] as const;
export type CardState = (typeof CARD_STATES)[number];

/** A state a later version of the server adds reads as a request that is over. */
export const stateOf = (card: RequestCard): CardState => CARD_STATES.find((s) => s === card.state) ?? "done";

/** The colour that says a state: at work, waits for the person, went wrong, something new, or nothing. */
export type CardTone = "work" | "wait" | "wrong" | "new" | "rest";
const TONES: Record<CardState, CardTone> = {
  queued: "rest",
  running: "work",
  waiting: "wait",
  paused: "wait",
  blocked: "wrong",
  stopped: "rest",
  unread: "new",
  done: "rest",
};
export const toneOf = (card: RequestCard): CardTone => TONES[stateOf(card)];

/** It is over: it can be put away. */
export const isOver = (card: RequestCard) => ["blocked", "stopped", "unread", "done"].includes(stateOf(card));

/** What is known of the request a card shows, to tell its steps. */
export function progressOf(
  card: RequestCard,
): Progress<RequestCard["steps"][number] & { tool: string | null }> {
  return {
    phase: card.status,
    steps: card.steps.map((s) => ({ ...s, tool: s.tool ?? null })),
    plan: Array.isArray(card.plan) ? (card.plan as PlanStep[]) : [],
    approvals: [],
    text: "",
  };
}

/** Where a request is in its steps, from 1. */
export function stepOf(stages: readonly Stage[]): { at: number; count: number } {
  return { at: currentStage(stages) + 1, count: stages.length };
}

/** The cards whose answer arrived, or that started waiting for the person, since `before`. */
export function news(before: readonly RequestCard[], now: readonly RequestCard[]): RequestCard[] {
  const was = new Map(before.map((c) => [c.run_id, stateOf(c)]));
  return now.filter((c) => {
    const state = stateOf(c);
    const then = was.get(c.run_id);
    return then !== undefined && then !== state && ["unread", "waiting", "blocked"].includes(state);
  });
}
