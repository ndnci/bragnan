// The ways through the questions of a topic, oldest first.

export const WAYS = ["first", "previous", "next", "last"] as const;
export type Way = (typeof WAYS)[number];

/** Where each way leads from `runId`; nothing where the topic ends. Null when it is not in the topic. */
export function topicWays<R extends { run_id: string }>(
  requests: readonly R[],
  runId: string,
): Record<Way, R | undefined> | null {
  const at = requests.findIndex((r) => r.run_id === runId);
  if (at < 0) return null;
  const end = requests.length - 1;
  return {
    first: at > 0 ? requests[0] : undefined,
    previous: requests[at - 1],
    next: requests[at + 1],
    last: at < end ? requests[end] : undefined,
  };
}

/** Somewhere the arrows of the keyboard already do something: a field, a slider, a table that scrolls. */
const TAKES_ARROWS =
  'input, textarea, select, pre, [contenteditable="true"], [role="slider"], [role="tablist"], [role="radiogroup"], [role="menu"], [role="listbox"], [role="grid"], .markdown-table, .run-steps';

/** The way a key asks for in an answer that has the whole window; Shift goes to the end of the topic. */
export function wayOfKey(
  e: Pick<
    KeyboardEvent,
    "key" | "shiftKey" | "ctrlKey" | "metaKey" | "altKey" | "target" | "defaultPrevented"
  >,
  rtl: boolean,
): Way | null {
  if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return null;
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return null;
  if (e.target instanceof Element && e.target.closest(TAKES_ARROWS)) return null;
  const forward = (e.key === "ArrowRight") !== rtl;
  if (e.shiftKey) return forward ? "last" : "first";
  return forward ? "next" : "previous";
}
