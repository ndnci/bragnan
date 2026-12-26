/** A request that waits for another one: an urgent one (ADR-0172), or one whose result it needs (ADR-0173). */

/** Which of their requests stop while an urgent one works, as the person chose. */
export const URGENT = ["all", "needed", "off"] as const;
export type Urgent = (typeof URGENT)[number];

/** A choice of a later version of the server reads as the first one. */
export const urgentRule = (said: string | undefined): Urgent => URGENT.find((u) => u === said) ?? "all";

/** Another request of the person, as one that has to do with it names it. */
export interface OtherRequest {
  id: string;
  /** Its title or what it was asked, on one short line; empty when nothing can be said of it. */
  request: string;
}

/** The request another one waits for, and goes on by itself after. */
export interface GivesWay extends OtherRequest {
  /** It needs its result; otherwise it lets an urgent one go first. */
  result: boolean;
}

function other(said: unknown): OtherRequest | null {
  const to = said as { id?: unknown; request?: unknown } | null | undefined;
  if (typeof to?.id !== "string") return null;
  const line = typeof to.request === "string" ? to.request.replace(/\s+/g, " ").trim() : "";
  return { id: to.id, request: line.length > 60 ? `${line.slice(0, 59).trimEnd()}…` : line };
}

/** What an event of the state of a request, or the request itself, says it waits for; null when it waits for none. */
export function givesWay(said: { gives_way_to?: unknown; waits_for?: unknown }): GivesWay | null {
  const urgent = other(said.gives_way_to);
  if (urgent) return { ...urgent, result: false };
  const needed = other(said.waits_for);
  return needed && { ...needed, result: true };
}

/** The request that handed this one over (ADR-0173): its words are the assistant's. Null for one the person sent. */
export const handedBy = (said: { handed_by?: unknown }): OtherRequest | null => other(said.handed_by);

/** The words for what it waits for: their key in `run`, and what they name. */
export function waitsWords(way: GivesWay): {
  key: "givesWay" | "givesWayUnnamed" | "waitsFor" | "waitsForUnnamed";
  request: string;
} {
  const key = way.result ? "waitsFor" : "givesWay";
  return { key: way.request ? key : `${key}Unnamed`, request: way.request };
}
