/**
 * What a connected service asks the person in the middle of an action (ADR-0164): the fields to fill in, what
 * is wrong with them, and what is sent. The web and the phone draw it, the rules are here.
 */

import type { PhoneAsks } from "./phone";

export interface QuestionChoice {
  value: string;
  title: string;
}

export type QuestionKind =
  "text" | "email" | "url" | "date" | "date_time" | "number" | "integer" | "switch" | "choice" | "choices";

export interface QuestionField {
  name: string;
  title: string;
  description?: string | null;
  kind: QuestionKind;
  required: boolean;
  choices: QuestionChoice[];
  default?: unknown;
  min?: number | null;
  max?: number | null;
}

export interface Question {
  key: string;
  message: string;
  /** A page to open instead of fields. */
  url?: string | null;
  fields: QuestionField[];
}

export interface ServerAsks {
  server: string;
  questions: Question[];
  /** The assistant asks the person's phone, instead of a service that asks them (ADR-0171). */
  phone?: PhoneAsks | null;
}

/** The value of a field while it is written: a date with its time is `YYYY-MM-DDTHH:MM`, on the clock here. */
export type Written = string | number | boolean | string[] | null;
/** For each question, by its key, what is written in its fields. */
export type Draft = Record<string, Record<string, Written>>;

export type Problem = "required" | "out_of_range" | "invalid";

/** What an event says, when it is a question. */
export function readAsks(v: unknown): ServerAsks | null {
  const a = v as ServerAsks | null | undefined;
  const asks = a && typeof a.server === "string" && Array.isArray(a.questions);
  return asks && (a.questions.length > 0 || a.phone) ? a : null;
}

const two = (n: number) => String(n).padStart(2, "0");

/** A moment as the clock here shows it. */
function here(moment: string): string {
  const d = new Date(moment);
  if (Number.isNaN(d.getTime())) return "";
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
}

function start(f: QuestionField): Written {
  const d = f.default;
  switch (f.kind) {
    case "switch":
      return d === true;
    case "choices":
      return Array.isArray(d)
        ? d.filter((x): x is string => f.choices.some((c) => c.value === x)).slice(0, f.max ?? undefined)
        : [];
    case "choice":
      return f.choices.some((c) => c.value === d) ? (d as string) : null;
    case "number":
    case "integer":
      return typeof d === "number" ? d : null;
    case "date_time":
      return typeof d === "string" ? here(d) : "";
    default:
      return typeof d === "string" ? d : "";
  }
}

/** The fields as they are first shown: with what the service proposes. */
export function draftOf(asks: ServerAsks): Draft {
  return Object.fromEntries(
    asks.questions.map((q) => [q.key, Object.fromEntries(q.fields.map((f) => [f.name, start(f)]))]),
  );
}

const empty = (v: Written | undefined) =>
  v === undefined || v === null || (typeof v === "string" && !v.trim()) || (Array.isArray(v) && !v.length);

/** What is wrong with what is written in a field, or nothing. The server checks the same. */
export function problemOf(f: QuestionField, v: Written | undefined): Problem | null {
  if (empty(v))
    return f.required && f.kind !== "choices" ? "required" : f.required && f.min ? "required" : null;
  const outside = (n: number) => (f.min != null && n < f.min) || (f.max != null && n > f.max);
  if (typeof v === "number") {
    if (f.kind === "integer" && !Number.isInteger(v)) return "invalid";
    return outside(v) ? "out_of_range" : null;
  }
  if (Array.isArray(v)) return outside(v.length) ? "out_of_range" : null;
  if (typeof v !== "string" || f.kind === "choice") return null;
  const text = v.trim();
  if (f.kind === "email" && !/^\S+@\S+$/.test(text)) return "invalid";
  if (f.kind === "url" && !/^https?:\/\/\S+$/i.test(text)) return "invalid";
  if (f.kind === "date_time" && !/T\d\d:\d\d$/.test(text)) return "required";
  return f.kind !== "date_time" && outside([...text].length) ? "out_of_range" : null;
}

/** Whether everything is filled in as it should. */
export function isComplete(asks: ServerAsks, draft: Draft): boolean {
  return asks.questions.every((q) => q.fields.every((f) => !problemOf(f, draft[q.key]?.[f.name])));
}

/** What is sent: without the fields left empty, and with moments as every clock reads them. */
export function replyOf(asks: ServerAsks, draft: Draft): Record<string, Record<string, unknown>> {
  return Object.fromEntries(
    asks.questions.map((q) => [
      q.key,
      Object.fromEntries(
        q.fields.flatMap((f) => {
          const v = draft[q.key]?.[f.name];
          // An empty list is an answer when one is wanted; an empty text is not.
          if (empty(v) && !(f.kind === "choices" && f.required)) return [];
          if (f.kind === "date_time") return [[f.name, new Date(v as string).toISOString()]];
          return [[f.name, typeof v === "string" ? v.trim() : v]];
        }),
      ),
    ]),
  );
}

/** The site of a page to open, which the person reads before they go there. */
export function siteOfPage(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
