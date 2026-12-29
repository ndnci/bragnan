/** What somebody does not like in an answer, said to the assistant as their next message (ADR-0237). */

export const DISLIKES = ["asked", "wrong", "missing", "long", "short", "unclear"] as const;
export type Dislike = (typeof DISLIKES)[number];

/** How many letters they may add. */
export const DISLIKE_WORDS = 2000;

/** The message to send: what is wrong, their own words, then what is wanted. */
export function dislikeMessage(
  picked: ReadonlySet<Dislike>,
  words: string,
  say: { reason: (d: Dislike) => string; again: string; about?: string },
): string {
  const why = DISLIKES.filter((d) => picked.has(d)).map(say.reason);
  return [[say.about, ...why].filter(Boolean).join(" "), words.trim(), say.again]
    .filter(Boolean)
    .join("\n\n");
}
