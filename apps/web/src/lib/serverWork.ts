import contract from "../../../../contracts/server-work.json";
import type { ServerWork, ServerWorkState } from "./api";

/** The name of a kind of work in the catalogs: `agent.run` is `agent_run` there, a dot being a level. */
export const kindKey = (kind: string) => kind.replaceAll(".", "_");

export const KINDS = Object.keys(contract.kinds);

const HOUR = 3600;

/**
 * Whether a request takes longer than it should: it worked twice the usual, or waited ten minutes for a start. Neither
 * counts from when it was asked: it may have waited for the person, or been stopped and taken up again the day after.
 */
export function isSlow(
  run: { status: string; research: boolean; worked: number; queuedAt: string | null },
  now: number,
): boolean {
  if (run.status === "queued")
    return run.queuedAt !== null && (now - Date.parse(run.queuedAt)) / 1000 > contract.waiting;
  if (run.status !== "running") return false;
  return run.worked > 2 * contract.kinds[run.research ? "agent.research" : "agent.run"];
}

/** `45 s`, `15 min` or `2 h`: how long a kind of work usually takes, in its largest whole unit. */
export function roundDuration(seconds: number): { value: number; unit: "second" | "minute" | "hour" } {
  if (seconds < 60) return { value: seconds, unit: "second" };
  if (seconds < HOUR) return { value: Math.round(seconds / 60), unit: "minute" };
  return { value: Math.round((seconds / HOUR) * 10) / 10, unit: "hour" };
}

export interface WorkFilter {
  words: string;
  state: ServerWorkState | null;
  person: string | null;
  late: boolean;
}

export type WorkSort = "what" | "person" | "state" | "since";

const ORDER: Record<ServerWorkState, number> = { running: 0, waiting: 1, planned: 2, failed: 3 };

/** What fits the filters, in the order asked. `name` is what each is called on screen. */
export function shownWork(
  work: readonly ServerWork[],
  { words, state, person, late }: WorkFilter,
  { by, descending }: { by: WorkSort; descending: boolean },
  name: (kind: string) => string,
): ServerWork[] {
  const asked = words.toLowerCase().split(/\s+/).filter(Boolean);
  const compare: Record<WorkSort, (a: ServerWork, b: ServerWork) => number> = {
    what: (a, b) => name(a.kind).localeCompare(name(b.kind)),
    person: (a, b) => (a.person ?? "").localeCompare(b.person ?? ""),
    state: (a, b) => ORDER[a.state] - ORDER[b.state] || a.since.localeCompare(b.since),
    since: (a, b) => a.since.localeCompare(b.since),
  };
  const found = work.filter((w) => {
    if ((state && w.state !== state) || (person && w.person_id !== person) || (late && !w.late)) return false;
    const said = `${name(w.kind)} ${w.kind} ${w.person ?? ""}`.toLowerCase();
    return asked.every((word) => said.includes(word));
  });
  found.sort(compare[by]);
  return descending ? found.reverse() : found;
}
