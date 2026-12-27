/** What the cells of a table say, and what is written in them (ADR-0182): the same words as the web's `CellView`. */
import { useFormatter, useTranslations } from "use-intl";
import type { Schemas } from "@bragnan/sdk";
import type { Theme } from "../theme";

export type Field = Schemas["TableField"];
export type Cell = string | number | boolean | string[] | null | undefined;
export type Cells = Record<string, Cell>;
export type Row = Omit<Schemas["TableRow"], "cells"> & { cells: Cells };
export type Labels = Record<string, string>;

/** What lives elsewhere, or is computed: read here, changed in the app on a wider screen. */
const READ_ONLY: readonly Field["kind"][] = ["person", "file", "row", "task", "formula"];
export const canWrite = (field: Field) => !READ_ONLY.includes(field.kind);

/** The column that names a row: its first text, as the server decides. */
export const titleField = (fields: readonly Field[]) =>
  fields.find((f) => f.kind === "text") ?? fields.find((f) => f.kind !== "formula");

export const isEmpty = (value: Cell) =>
  value === null || value === undefined || value === "" || (Array.isArray(value) && value.length === 0);

export function useWords() {
  const t = useTranslations("shared.tables");
  const format = useFormatter();
  return (field: Field, value: Cell, labels: Labels = {}): string => {
    if (value === null || value === undefined || value === "") return "";
    if (typeof value === "boolean") return t(value ? "yes" : "no");
    if (typeof value === "number") {
      const { currency, decimals, unit } = field.options;
      const digits =
        typeof decimals === "number"
          ? { minimumFractionDigits: decimals, maximumFractionDigits: decimals }
          : { maximumFractionDigits: field.kind === "money" ? 2 : 4 };
      if (field.kind === "money" && currency)
        return format.number(value, { style: "currency", currency, ...digits });
      const said = format.number(value, digits);
      return unit ? `${said} ${unit}` : said;
    }
    const choice = (id: string) => field.options.choices?.find((c) => c.id === id)?.name ?? id;
    if (Array.isArray(value))
      return value.map((id) => (field.kind === "tags" ? choice(id) : (labels[id] ?? t("gone")))).join(", ");
    if (field.kind === "choice") return choice(value);
    if (field.kind === "date" || field.kind === "date_time") {
      const at = new Date(field.kind === "date" ? `${value}T00:00:00Z` : value);
      if (Number.isNaN(at.getTime())) return value;
      return field.kind === "date"
        ? format.dateTime(at, { dateStyle: "medium", timeZone: "UTC" })
        : format.dateTime(at, { dateStyle: "medium", timeStyle: "short" });
    }
    return value;
  };
}

/** The colour of a choice, readable on both themes. */
export function inkOf(color: string | undefined, theme: Theme): string {
  switch (color) {
    case "violet":
      return theme.accent;
    case "blue":
      return theme.chart[0] ?? theme.accent;
    case "green":
      return theme.ok;
    case "amber":
      return theme.warn;
    case "red":
      return theme.danger;
    default:
      return theme.muted;
  }
}
