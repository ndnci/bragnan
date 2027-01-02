// A form on a page: the columns of a table that are asked, and what is still missing before a press adds the row.

interface Column {
  key: string;
  kind: string;
  required?: boolean;
}

/** What can be filled in: a formula is computed. */
export const fillable = <F extends Column>(fields: readonly F[]): F[] =>
  fields.filter((f) => f.kind !== "formula");

/** The columns of a form in their order; all of them when none was chosen. One the table needs is asked all the same, at the end. */
export function askedFields<F extends Column>(
  fields: readonly F[],
  chosen: readonly string[] | undefined,
): F[] {
  const all = fillable(fields);
  const those = (chosen ?? []).flatMap((key) => all.find((f) => f.key === key) ?? []);
  if (those.length === 0) return all;
  return [...those, ...all.filter((f) => f.required && !those.includes(f))];
}

const nothing = (v: unknown) =>
  v === undefined || v === null || v === "" || (Array.isArray(v) && v.length === 0);

/** What a row still lacks. A box that is not ticked says no: it lacks nothing. */
export const lacking = <F extends Column>(
  asked: readonly F[],
  cells: Readonly<Record<string, unknown>>,
): F[] => asked.filter((f) => f.required && f.kind !== "checkbox" && nothing(cells[f.key]));

/** Whether nothing was filled in. */
export const isBlank = (cells: Readonly<Record<string, unknown>>): boolean =>
  Object.values(cells).every(nothing);
