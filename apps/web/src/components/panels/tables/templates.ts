import type { FieldKind } from "@/lib/tables";

/**
 * Tables to start from: what each column is called, and its choices, are in the catalogs
 * (`tables.templates.<id>`), so a table begins in the person's language.
 */
type Column = {
  key: string;
  kind: FieldKind;
  choices?: Record<string, string>;
  unique?: true;
  required?: true;
};
type Template = { id: string; icon: string; color: string; columns: readonly Column[] };

export const TEMPLATES = [
  {
    id: "applications",
    icon: "briefcase",
    color: "violet",
    columns: [
      { key: "job", kind: "text", required: true },
      { key: "company", kind: "text" },
      {
        key: "state",
        kind: "choice",
        choices: { toSend: "grey", sent: "blue", interview: "amber", offer: "green", refused: "red" },
      },
      { key: "sentOn", kind: "date" },
      { key: "link", kind: "url", unique: true },
      { key: "pay", kind: "money" },
      { key: "notes", kind: "long_text" },
    ],
  },
  {
    id: "prospects",
    icon: "building",
    color: "blue",
    columns: [
      { key: "name", kind: "text", required: true },
      { key: "email", kind: "email", unique: true },
      { key: "phone", kind: "phone" },
      {
        key: "state",
        kind: "choice",
        choices: { toContact: "grey", contacted: "blue", interested: "amber", won: "green", lost: "red" },
      },
      { key: "amount", kind: "money" },
      { key: "followUp", kind: "date" },
      { key: "notes", kind: "long_text" },
    ],
  },
  {
    id: "stock",
    icon: "shopping-cart",
    color: "amber",
    columns: [
      { key: "product", kind: "text", required: true },
      { key: "shop", kind: "url", unique: true },
      { key: "price", kind: "money" },
      { key: "state", kind: "choice", choices: { inStock: "green", few: "amber", soldOut: "red" } },
      { key: "seenAt", kind: "date_time" },
    ],
  },
  {
    id: "expenses",
    icon: "chart-bar",
    color: "green",
    columns: [
      { key: "what", kind: "text", required: true },
      { key: "amount", kind: "money" },
      { key: "day", kind: "date" },
      {
        key: "category",
        kind: "choice",
        choices: { home: "blue", food: "green", transport: "amber", leisure: "violet", other: "grey" },
      },
      { key: "receipt", kind: "file" },
    ],
  },
  {
    id: "contacts",
    icon: "users",
    color: "blue",
    columns: [
      { key: "name", kind: "text", required: true },
      { key: "email", kind: "email" },
      { key: "phone", kind: "phone" },
      { key: "birthday", kind: "date" },
      { key: "groups", kind: "tags", choices: { family: "violet", friends: "green", work: "blue" } },
    ],
  },
  {
    id: "reading",
    icon: "book",
    color: "violet",
    columns: [
      { key: "title", kind: "text", required: true },
      { key: "by", kind: "text" },
      { key: "state", kind: "choice", choices: { later: "grey", now: "blue", done: "green" } },
      { key: "score", kind: "number" },
      { key: "link", kind: "url" },
    ],
  },
] as const satisfies readonly Template[];

export type TemplateId = (typeof TEMPLATES)[number]["id"];
