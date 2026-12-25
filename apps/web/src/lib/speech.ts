import type { PresenceState } from "./store";

/**
 * What the sphere shows: its state, except at rest: without a model it says it cannot answer, and while
 * this device listens for its phrase it says so (never over what it is doing).
 */
export function shownPresence(
  presence: PresenceState,
  unconfigured: boolean,
  watching = false,
): PresenceState {
  if (presence !== "idle") return presence;
  return unconfigured ? "unconfigured" : watching ? "watching" : "idle";
}

/** Something the sphere has to say, before its words: see components/sphere/SphereSpeech.tsx. */
export type SpeechTopic = { id: string; kind: "noModel" } | { id: string; kind: "approvals"; count: number };

/**
 * What the sphere has to say, the most important first: that it has no model, then the actions
 * waiting for an answer (not while a request on screen asks its own question). An id changes
 * with what is said, so a message hidden by the person comes back when there is news.
 */
export function speechTopics(s: {
  unconfigured: boolean;
  waiting: number;
  presence: PresenceState;
}): SpeechTopic[] {
  const topics: SpeechTopic[] = [];
  if (s.unconfigured) topics.push({ id: "no-model", kind: "noModel" });
  if (s.waiting > 0 && s.presence !== "waitingConfirmation") {
    topics.push({ id: `approvals-${s.waiting}`, kind: "approvals", count: s.waiting });
  }
  return topics;
}
