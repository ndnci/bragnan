/** The rows of a table of an answer: what their formulas give, the search and the order people ask. */
import { valueOf, type Scope } from "./formula";
import type { Cell, TableColumn, TableView } from "./views";

/** Lower case, without accents: "sao" finds "São Paulo". */
export const fold = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

export const isNumber = (c: TableColumn) => c.type === "number" || c.type === "bar";

/** The rows with their formulas computed. */
export function worthOf({ rows, columns }: TableView, scope: Scope): Cell[][] {
  return rows.map((row) =>
    columns.map((column, c): Cell => {
      const cell = row[c] ?? null;
      if (isNumber(column)) return valueOf(cell, scope) ?? cell;
      // A number may be written in any column, and a formula too.
      return typeof cell === "string" && /^=\s*\S/.test(cell) ? (valueOf(cell, scope) ?? cell) : cell;
    }),
  );
}

export interface Sort {
  by: number;
  down: boolean;
}

/** Once up, once down, then as it was written. */
export const nextSort = (sort: Sort | null, by: number): Sort | null =>
  sort?.by !== by ? { by, down: false } : sort.down ? null : { by, down: true };

/** The rows that have every word of the search, in the order asked. */
export function arranged(worth: Cell[][], search: string, sort: Sort | null, locale: string): Cell[][] {
  const words = fold(search).split(/\s+/).filter(Boolean);
  const kept = worth.filter((row) => {
    const text = fold(row.join(" "));
    return words.every((w) => text.includes(w));
  });
  if (!sort) return kept;
  const collator = new Intl.Collator(locale, { numeric: true });
  const order = (a: Cell | undefined, b: Cell | undefined) =>
    typeof a === "number" && typeof b === "number" ? a - b : collator.compare(String(a), String(b));
  // What is empty stays at the end, whichever way it is sorted.
  const empty = (c: Cell | undefined) => c === null || c === undefined || c === "";
  return [...kept].sort((a, b) => {
    const [x, y] = [a[sort.by], b[sort.by]];
    if (empty(x) || empty(y)) return +empty(x) - +empty(y);
    return sort.down ? -order(x, y) : order(x, y);
  });
}

export const sumOf = (rows: Cell[][], c: number) =>
  rows.reduce((sum, row) => sum + (typeof row[c] === "number" ? row[c] : 0), 0);

/** The largest number of each column, for the bars behind them. */
export const largestOf = (worth: Cell[][], columns: TableColumn[]) =>
  columns.map((_, c) =>
    Math.max(0, ...worth.map((row) => (typeof row[c] === "number" ? Math.abs(row[c]) : 0))),
  );

/** Rows as a CSV file a spreadsheet opens. */
export function toCsv(rows: readonly (readonly (Cell | undefined)[])[]): string {
  const written = (value: Cell | undefined) => {
    if (value === null || value === undefined) return "";
    // A spreadsheet runs what starts like a formula: text from elsewhere stays text.
    const text = typeof value === "string" && /^[=+\-@\t\r]/.test(value) ? `'${value}` : String(value);
    return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
  };
  return `${rows.map((row) => row.map(written).join(",")).join("\r\n")}\r\n`;
}
