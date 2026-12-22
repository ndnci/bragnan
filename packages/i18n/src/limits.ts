import limits from "../../../contracts/limits.json";

type Limits = Omit<typeof limits, "$comment">;
export type LimitName = keyof Limits;
type Catalog = { [key: string]: Catalog | string | string[] };

/** `{$documentMb}` in a text: a number of the code (contracts/limits.json), never written by hand. */
export const LIMIT = /\{\$(\w+)\}/g;

const known: Readonly<Record<string, unknown>> = limits;

/** A limit, written as a language writes numbers. */
export function limit(name: string, locale: string): string {
  const of = known[name];
  if (typeof of !== "object" || of === null || !("value" in of))
    throw new Error(`No limit is named ${name}.`);
  // The numerals of the texts around it: Arabic and Hindi catalogs are written with 0 to 9.
  return new Intl.NumberFormat(`${locale}-u-nu-latn`).format(Number(of.value));
}

/** A catalog with the numbers its texts name. */
export function withLimits<T>(catalog: T, locale: string): T {
  const fill = (node: Catalog[string]): Catalog[string] => {
    if (typeof node === "string")
      return node.includes("{$") ? node.replace(LIMIT, (_, name: string) => limit(name, locale)) : node;
    if (Array.isArray(node)) return node.map((item) => fill(item) as string);
    return Object.fromEntries(Object.entries(node).map(([key, value]) => [key, fill(value)]));
  };
  return fill(catalog as Catalog) as T;
}
