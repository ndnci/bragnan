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
