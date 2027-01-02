// A table shown as columns of cards, one column for each value of a choice or of a box: the web and the phone put the rows in the
// same ones.

import { ofKinds } from "./tableChart";

interface Column {
  key: string;
  kind: string;
}
export interface LaneColumn extends Column {
  required?: boolean;
  options: { choices?: readonly { id?: string; name: string; color?: string }[] };
}
interface Row {
  cells: Readonly<Record<string, unknown>>;
}

/** The column of the rows that say nothing. */
export const NO_LANE = "none";

/** One lane per value: a choice, or a box ticked or not. */
export const laneFields = <F extends Column>(fields: readonly F[]): F[] =>
  ofKinds(fields, ["choice", "checkbox"]);

/** The lane a row is in. A choice that is gone since is no lane. */
export function laneOf(field: LaneColumn, row: Row): string {
  const value = row.cells[field.key];
  if (field.kind === "checkbox") return String(value === true);
  return typeof value === "string" && field.options.choices?.some((c) => c.id === value) ? value : NO_LANE;
}

/** What a row of this lane holds. */
export const valueOfLane = (field: LaneColumn, lane: string): string | boolean | null =>
  field.kind === "checkbox" ? lane === "true" : lane === NO_LANE ? null : lane;

export interface TableLane<R> {
  id: string;
  name: string;
  /** The colour of the choice, as the table keeps it; `yes` for a ticked box. */
  color?: string;
  rows: R[];
}

/** The lanes in their order. The one without a value is there to put a card back, unless every row must say something. */
export function lanesOf<R extends Row>(
  field: LaneColumn,
  rows: readonly R[],
  words: { without: string; yes: string; no: string },
): TableLane<R>[] {
  const lane = (id: string, name: string, color?: string): TableLane<R> => ({
    id,
    name,
    color,
    rows: rows.filter((r) => laneOf(field, r) === id),
  });
  if (field.kind === "checkbox") return [lane("false", words.no), lane("true", words.yes, "yes")];
  const without = lane(NO_LANE, words.without);
  return [
    ...(field.required && without.rows.length === 0 ? [] : [without]),
    ...(field.options.choices ?? []).map((c) => lane(c.id ?? "", c.name, c.color)),
  ];
}

/** The columns a card says under its name: the first ones that hold something. */
export const saidOn = <F extends Column>(
  fields: readonly F[],
  row: Row,
  apart: readonly (string | undefined)[],
  most = 3,
): F[] =>
  fields
    .filter((f) => {
      const v = row.cells[f.key];
      return (
        !apart.includes(f.key) &&
        v !== null &&
        v !== undefined &&
        v !== "" &&
        v !== false &&
        !(Array.isArray(v) && v.length === 0)
      );
    })
    .slice(0, most);
