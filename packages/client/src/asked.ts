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
    default:
      return null;
  }
}

export type WhyAsked =
  | "outsideContent"
  | "unknownAddress"
  | "why.trap"
  | "why.privateKey"
  | "why.card"
  | "why.key"
  | "why.secondOpinion"
  | "why.noOpinion";
