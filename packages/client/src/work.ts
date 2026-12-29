/**
 * What a request did on the way to its answer, in its order (ADR-0236): what it thought, what it said before its
 * actions, the actions, and what the person wrote meanwhile. Shown as it comes, then folded away under the time it worked.
 */

import { isInner } from "./stages";

export type WorkLine =
  | { kind: "said" | "thought"; text: string; /** It is still being thought. */ live?: boolean }
  /** What the person wrote meanwhile. */
  | { kind: "yours"; text: string }
  /** The id of a step of the request. */
  | { kind: "step"; id: string };

export interface Work {
  lines: WorkLine[];
  /** How long it worked before now, in milliseconds: what it waited for the person is not work. */
  ms: number;
  /** Since when it works, in milliseconds since 1970; null when it does not. */
  since: number | null;
}

export const NO_WORK: Work = { lines: [], ms: 0, since: null };

const isLive = (line: WorkLine | undefined): line is WorkLine & { kind: "thought"; text: string } =>
  line?.kind === "thought" && !!line.live;

/** With a piece of what it thinks now. */
export function withThought(work: Work, piece: string): Work {
  if (!piece) return work;
  const last = work.lines.at(-1);
  return {
    ...work,
    lines: isLive(last)
      ? [...work.lines.slice(0, -1), { ...last, text: last.text + piece }]
      : [...work.lines, { kind: "thought", text: piece, live: true }],
  };
}

/** With what a `run.aloud` event says, whole: a thought takes the place of its pieces. */
export function withAloud(work: Work, payload: Record<string, unknown>): Work {
  const text = typeof payload.text === "string" ? payload.text.trim() : "";
  const kind = payload.kind === "thought" ? "thought" : "said";
  const lines = kind === "thought" && isLive(work.lines.at(-1)) ? work.lines.slice(0, -1) : work.lines;
  if (!text) return lines === work.lines ? work : { ...work, lines };
  return { ...work, lines: [...lines, { kind, text: payload.cut === true ? `${text}…` : text }] };
}

/** With what the person wrote meanwhile, in their words. */
export const withYours = (work: Work, text: string): Work =>
  text.trim() ? { ...work, lines: [...work.lines, { kind: "yours", text: text.trim() }] } : work;

/** With an action. */
export function withStep(work: Work, id: string): Work {
  if (work.lines.some((l) => l.kind === "step" && l.id === id)) return work;
  return { ...work, lines: [...work.lines, { kind: "step", id }] };
}

/** With what the request became, and when. */
export function withPhase(work: Work, phase: string, at: unknown): Work {
  const time = typeof at === "string" ? Date.parse(at) : NaN;
  const when = Number.isNaN(time) ? Date.now() : time;
  if (phase === "running") return work.since === null ? { ...work, since: when } : work;
  // It thinks no more: a piece whose end was not heard stays as it is.
  const lines = work.lines.some(isLive)
    ? work.lines.map((l) => (isLive(l) ? { kind: l.kind, text: l.text } : l))
    : work.lines;
  if (work.since === null) return lines === work.lines ? work : { ...work, lines };
  return { lines, ms: work.ms + Math.max(0, when - work.since), since: null };
}

/** A line as it is shown: a step with what is known of it, or words. */
export type ShownLine<S> = { step: S } | { step: null; line: Exclude<WorkLine, { kind: "step" }> };

/** The lines to show: a step that only serves another one is not. */
export function shownLines<S extends Parameters<typeof isInner>[0] & { id: string }>(
  work: Work,
  steps: readonly S[],
): ShownLine<S>[] {
  return work.lines.flatMap((line): ShownLine<S>[] => {
    if (line.kind !== "step") return [{ step: null, line }];
    const step = steps.find((s) => s.id === line.id);
    return step && !isInner(step) ? [{ step }] : [];
  });
}

/** How long it worked, in seconds: at least one. */
export const workedSeconds = (work: Work, now: number): number =>
  Math.max(1, Math.round((work.ms + (work.since === null ? 0 : Math.max(0, now - work.since))) / 1000));

/** The first line of a thought, without its marks: what is read of it before it is opened. */
export function plain(text: string): string {
  return text
    .replace(/\*\*|__|`/g, "")
    .replace(/^\s*#{1,6}\s+/gm, "")
    .trim();
}
