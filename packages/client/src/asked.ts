/** The connected service an action goes to (ADR-0225). */
export interface AskedService {
  name: string;
  /** Everything of it can be allowed for good from here: not when it says that this action destroys something. */
  always: boolean;
}

/** What the server says of that service. */
export function readService(said: unknown): AskedService | null {
  const { name, always } = (said ?? {}) as { name?: unknown; always?: unknown };
  return typeof name === "string" && name ? { name, always: always === true } : null;
}

/** One thing a request for approval shows: the name of an argument, its value, and the language of code. */
export interface Shown {
  name: string;
  text: string;
  code?: string | null;
}

/**
 * What an approval is about, for a card that has the name of the action already: the description begins
 * with that name, for the places that show nothing else (a chat).
 */
export function whatIsAsked(title: string, summary: string): string {
  if (summary === title) return "";
  return summary.startsWith(`${title}:`) ? summary.slice(title.length + 1).trim() : summary;
}

/** Why an action asks beyond its own rule, as a key of the texts of the approval, and whether it needs care. */
export function whyAsked(
  reason: string | null | undefined,
  detail: string | null | undefined,
): { text: WhyAsked; care: boolean } | null {
  switch (reason) {
    case "outside_content":
      return { text: "outsideContent", care: false };
    case "unknown_address":
      return { text: "unknownAddress", care: false };
    case "trap":
      return { text: "why.trap", care: true };
    case "secret":
      return {
        text: detail === "private_key" ? "why.privateKey" : detail === "card" ? "why.card" : "why.key",
        care: true,
      };
    case "second_opinion":
      return { text: detail ? "why.secondOpinion" : "why.noOpinion", care: true };
    case "own_check":
      return { text: "why.ownCheck", care: true };
    case "own_check_failed":
      return { text: "why.ownCheckFailed", care: true };
    default:
      return null;
  }
}

/** Whether accepting everything would answer it (ADR-0283): what somebody else may be behind, and their own checks, still wait. */
export const acceptable = (reason: string | null | undefined): boolean =>
  !["trap", "secret", "own_check", "own_check_failed"].includes(reason ?? "");

/**
 * What an answer that counts for longer is about, as a key of the texts: any address, every call of the action, or
 * no second look before it, for an action that runs without asking and that a doubt stopped (ADR-0195).
 */
export function longerAbout(reason: string | null | undefined): "anyAddress" | "sameAction" | "noDoubt" {
  return reason === "unknown_address" ? "anyAddress" : reason === "second_opinion" ? "noDoubt" : "sameAction";
}

export type WhyAsked =
  | "outsideContent"
  | "unknownAddress"
  | "why.trap"
  | "why.privateKey"
  | "why.card"
  | "why.key"
  | "why.secondOpinion"
  | "why.noOpinion"
  | "why.ownCheck"
  | "why.ownCheckFailed";
