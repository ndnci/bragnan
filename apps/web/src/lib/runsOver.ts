import type { RunView } from "./runStream";

/** Requests that are over, as they were last read: a thread takes them out of the page and puts them back. */
const over = new Map<string, RunView>();
const OVER_KEPT = 80;

export const overAs = (runId: string) => over.get(runId);

export function keepOver(runId: string, view: RunView) {
  over.delete(runId);
  over.set(runId, view);
  for (const oldest of over.keys()) {
    if (over.size <= OVER_KEPT) break;
    over.delete(oldest);
  }
}

/** Forgets one: it was taken up again. */
export const forgetOne = (runId: string) => over.delete(runId);

/** Forgets every request that was read: another person may sign in on this tab. */
export const forgetOver = () => over.clear();
