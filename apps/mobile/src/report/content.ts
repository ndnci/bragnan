/**
 * What a report of an answer holds, and how it is sent (ADR-0248). The site that receives it has the same reasons and
 * lengths: one published is never renamed. Nothing here says who the person is, nor which Bragnan they use.
 */

export const REASONS = ["hate", "sexual", "violence", "danger", "false", "other"] as const;
export type Reason = (typeof REASONS)[number];

/** Letters of the comment, and of the answer when it goes too. */
export const COMMENT_LENGTH = 1000;
export const ANSWER_LENGTH = 8000;

export interface Report {
  reason: Reason;
  comment?: string;
  answer?: string;
  appVersion: string;
  system: string;
  language: string;
}

/** The beginning of a text, never cut in the middle of a character. */
export function beginning(text: string, most: number): string {
  if (text.length <= most) return text;
  return text.slice(0, most).replace(/[\uD800-\uDBFF]$/, "");
}

/** `Android 16`; the name alone when the version is not made of numbers, as before a release of Android. */
export function systemOf(os: string, version: string): string {
  const name = os === "ios" ? "iOS" : "Android";
  return /^\d{1,3}(\.\d{1,3}){0,2}$/.test(version) ? `${name} ${version}` : name;
}

export function reportOf(said: {
  reason: Reason;
  comment: string;
  /** The text of the answer, only when the person wants it to go. */
  answer: string | null;
  appVersion: string;
  system: string;
  language: string;
}): Report {
  const comment = beginning(said.comment.trim(), COMMENT_LENGTH);
  const answer = beginning(said.answer?.trim() ?? "", ANSWER_LENGTH);
  return {
    reason: said.reason,
    ...(comment && { comment }),
    ...(answer && { answer }),
    appVersion: said.appVersion,
    system: said.system,
    language: said.language,
  };
}

/** `many`: this network sent its share for today. */
export type Outcome = "sent" | "many" | "failed";

/** Sends it once, straight from the phone: no instance sees it, and nothing is tried again by itself. */
export async function sendReport(url: string, report: Report, send: typeof fetch = fetch): Promise<Outcome> {
  const wait = new AbortController();
  const late = setTimeout(() => wait.abort(), 20_000);
  try {
    const r = await send(url, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify(report),
      credentials: "omit",
      signal: wait.signal,
    });
    return r.ok ? "sent" : r.status === 429 ? "many" : "failed";
  } catch {
    return "failed";
  } finally {
    clearTimeout(late);
  }
}
