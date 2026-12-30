import type { ApiSetup, ApiSetupInput } from "@/lib/api";

/**
 * A header sent with every call: its value is written, or is in an item of the vault, after `value`. `item` is
 * then the item, or a field a person added to it ({@link fieldOf}).
 */
export type HeaderRow = { name: string; value: string; item: string | null };

/** A field of an item of the vault, as one choice of a list. */
export const fieldOf = (item: string, field?: string | null) => (field ? `${item}#${field}` : item);

const secretOf = (choice: string) => {
  const [item = "", field] = choice.split("#");
  return field ? { item, field } : { item };
};

/** `@` at the beginning or after a space asks for the vault; in an address (`me@example.com`) it is a letter. */
export const asksForVault = (value: string) => /(^|\s)@$/.test(value);

export const headerRows = (s: Pick<ApiSetup, "headers" | "secret_headers">): HeaderRow[] => [
  ...Object.entries(s.headers).map(([name, value]) => ({ name, value, item: null })),
  ...Object.entries(s.secret_headers).map(([name, h]) => ({
    name,
    value: h.before ?? "",
    item: fieldOf(h.item, h.field),
  })),
];

/** What the server takes. A line without a name is one that was not filled in. */
export function headersToSend(
  rows: HeaderRow[],
): Required<Pick<ApiSetupInput, "headers" | "secret_headers">> {
  const named = rows.map((r) => ({ ...r, name: r.name.trim() })).filter((r) => r.name);
  return {
    headers: Object.fromEntries(named.filter((r) => !r.item).map((r) => [r.name, r.value.trim()])),
    secret_headers: Object.fromEntries(
      named.flatMap((r) => (r.item ? [[r.name, { ...secretOf(r.item), before: r.value }]] : [])),
    ),
  };
}
