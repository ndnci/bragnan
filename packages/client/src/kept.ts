/**
 * The texts that Bragnan keeps up to date on a page (ADR-0307): what a person fills in, and what its widget says. The web and the
 * phone share it.
 */
import type { Schemas } from "@bragnan/sdk";
import { MICROS, toMicros } from "./money";

export type KeptText = Schemas["KeptText"];
export type NewKeptText = Schemas["NewKeptText"];
type Day = KeptText["days"][number];

/** The rhythms within a day, in hours (`HOURS` of `crates/automations/src/kept.rs`). */
export const KEPT_HOURS = [1, 2, 3, 6, 12] as const;
/** What is asked, at most (`MAX_ASKS`). */
export const KEPT_ASKS = 2000;

export interface KeptDraft {
  asks: string;
  /** Hours between two texts, or `days`: at a time, on some days. */
  every: string;
  time: string;
  days: Day[];
  /** The most it may cost in a month, as it is typed. */
  cap: string;
}

/** A new one: once a day, and a cap that the person sees and changes. */
export const FIRST_KEPT: KeptDraft = {
  asks: "",
  every: "days",
  time: "08:00",
  days: ["MO", "TU", "WE", "TH", "FR", "SA", "SU"],
  cap: "1",
};

export function draftOfKept(text: KeptText): KeptDraft {
  return {
    asks: text.asks,
    every: text.hours ? String(text.hours) : "days",
    time: text.time ?? FIRST_KEPT.time,
    days: text.days.length ? text.days : FIRST_KEPT.days,
    cap: text.monthly_budget_micros ? String(text.monthly_budget_micros / MICROS) : FIRST_KEPT.cap,
  };
}

/** Whether all that it needs is there. */
export const keptReady = (d: KeptDraft) =>
  d.asks.trim() !== "" &&
  (d.every !== "days" || (d.days.length > 0 && /^\d\d:\d\d$/.test(d.time))) &&
  (toMicros(d.cap) ?? 0) > 0;

export function keptOf(d: KeptDraft, name: string): NewKeptText {
  return {
    name: name.trim() || null,
    asks: d.asks.trim(),
    ...(d.every === "days" ? { time: d.time, days: d.days } : { hours: Number(d.every) }),
    monthly_budget_micros: toMicros(d.cap) ?? 0,
  };
}

/** What its widget says under the text, besides the text: the first that is true. */
export type KeptStanding = "writing" | "gave_up" | "paused" | "spent" | "failed" | "on";

export function standingOf(text: KeptText): KeptStanding {
  if (text.writing) return "writing";
  if (text.state !== "on") return text.state;
  return text.failed ? "failed" : "on";
}
