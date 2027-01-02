/**
 * What the server says of what changed (ADR-0189): the stream of the cards names the kind, and what is on screen is
 * read again then, instead of every few seconds.
 */

/** Read again this often all the same, in case a word was lost: the only interval of what the server tells of. */
export const LIVE_REREAD_MS = 120_000;

const KINDS = [
  "inbox",
  "automations",
  "computers",
  "people",
  "tables",
  "copies",
  "comments",
  "guidance",
  "pages",
  "threads",
  "tasks",
  "files",
  "calendar",
  "memory",
  "health",
  "goals",
  "bank",
  "spending",
  "values",
  "homes",
] as const;
export type ChangeKind = (typeof KINDS)[number];

/** Each kind that changed, with the ids of what did; none when it is all of its kind. */
export type Changes = Partial<Record<ChangeKind, string[]>>;

/** Everything there is: after a cut, nobody knows what was missed. */
export const EVERYTHING: Changes = Object.fromEntries(KINDS.map((k) => [k, []]));

/** Reads a `changed` event; what this version does not know is left out. */
export function changesOf(data: string): Changes {
  let told: unknown;
  try {
    told = JSON.parse(data);
  } catch {
    return {};
  }
  if (typeof told !== "object" || told === null) return {};
  if ("all" in told) return EVERYTHING;
  return Object.fromEntries(
    KINDS.flatMap((kind) => {
      const ids = (told as Record<string, unknown>)[kind];
      return Array.isArray(ids) ? [[kind, ids.filter((id) => typeof id === "string")]] : [];
    }),
  );
}
