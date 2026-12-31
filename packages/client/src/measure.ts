import { valueOf, type Scope } from "./formula";

/** How a number is written: a currency, `%` or any unit. */
export interface Measure {
  unit?: string;
  decimals?: number;
}

/** Text with its formulas computed: `{= price * people}` in a title or a sentence. */
export function fillIn(text: string, scope: Scope, write: (n: number, measure: Measure) => string): string {
  return text.replace(
    /\{=([^{}|]{1,500})(?:\|([^{}|]{1,20}))?\}/g,
    (whole, formula: string, unit?: string) => {
      const n = valueOf(formula, scope);
      return n === null ? whole : write(n, { unit: unit?.trim() });
    },
  );
}

/** A number in the person's language, with its currency or unit. */
export function writeNumber(n: number, { unit, decimals }: Measure, locale: string): string {
  // As many digits as help: none for large numbers, a few for small ones.
  const free = Math.abs(n) >= 1000 ? 0 : Math.abs(n) >= 1 || n === 0 ? 2 : 4;
  const most = Math.min(10, Math.max(0, Math.trunc(decimals ?? free)));
  const digits = { minimumFractionDigits: decimals === undefined ? 0 : most, maximumFractionDigits: most };
  if (unit && /^[A-Z]{3}$/.test(unit)) {
    try {
      // A price is written 34 € or 34.50 €, never 34.5 €.
      const cents = decimals === undefined && Number.isInteger(n) ? 0 : undefined;
      return new Intl.NumberFormat(locale, {
        style: "currency",
        currency: unit,
        ...(decimals === undefined ? { minimumFractionDigits: cents, maximumFractionDigits: cents } : digits),
      }).format(n);
    } catch {
      // Not a currency after all: a unit like any other.
    }
  }
  const number = new Intl.NumberFormat(locale, digits).format(n);
  if (unit === "%") return new Intl.NumberFormat(locale, { ...digits, style: "percent" }).format(n / 100);
  return unit ? `${number}\u00a0${unit}` : number;
}

/** What stands before and after a number that is typed, where this language writes it: `$` before, ` km` after. */
export function around(unit: string, locale: string): { prefix: string; suffix: string } {
  const one = new Intl.NumberFormat(locale).format(1);
  const [prefix = "", suffix = ""] = writeNumber(1, { unit }, locale).split(one);
  return { prefix, suffix };
}

/** The size of a file in the unit people read it in: 120 bytes, 34 kB, 5.2 MB. */
export function inUnit(bytes: number): {
  value: number;
  unit: "byte" | "kilobyte" | "megabyte" | "gigabyte";
} {
  if (bytes < 1024) return { value: bytes, unit: "byte" };
  if (bytes < 1024 ** 2) return { value: bytes / 1024, unit: "kilobyte" };
  if (bytes < 1024 ** 3) return { value: bytes / 1024 ** 2, unit: "megabyte" };
  return { value: bytes / 1024 ** 3, unit: "gigabyte" };
}
