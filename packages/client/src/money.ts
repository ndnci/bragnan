/** What writes a number in the person's language: `useFormatter()` of next-intl and of use-intl. */
export interface Numbers {
  number(value: number, options?: NumberStyle): string;
}

/** What is asked of it here. The libraries have option types of their own, wider or narrower than `Intl`'s. */
export interface NumberStyle {
  style?: "currency" | "unit";
  currency?: string;
  unit?: string;
  unitDisplay?: "long";
  minimumFractionDigits?: number;
  maximumFractionDigits?: number;
}

/** Amounts are stored in micro-units (1 unit = 1 000 000). */
export const MICROS = 1_000_000;

/** Formats micro-units as money in the user's locale; tiny amounts keep enough digits to stay non-zero. */
export function formatMoney(format: Numbers, micros: number, currency: string) {
  const value = micros / MICROS;
  const digits = value !== 0 && Math.abs(value) < 0.01 ? 4 : 2;
  return format.number(value, {
    style: "currency",
    currency,
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

/** A price as it was entered: $0.039 an image is not $0.04. */
export function formatPrice(format: Numbers, micros: number, currency: string) {
  return format.number(micros / MICROS, {
    style: "currency",
    currency,
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  });
}

/** Parses a money amount typed by the user (dot or comma decimals) into micro-units. */
export function toMicros(input: string | number): number | null {
  const n = typeof input === "number" ? input : Number(String(input).replace(",", ".").trim());
  if (!Number.isFinite(n) || n < 0) return null;
  return Math.round(n * MICROS);
}
