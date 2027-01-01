import { capital } from "@bragnan/client/capital";
import { RATED } from "@bragnan/client/pages";
import countries from "@bragnan/reference/countries.json";
import currencies from "@bragnan/reference/currencies.json";
import languages from "@bragnan/reference/languages.json";
import regions from "@bragnan/reference/regions.json";
import type { Option, OptionData } from "./options";

/** The values the server accepts where the whole list is known (`packages/reference`). */

/** Its name in a language, or in English when the browser does not have that language. */
export function nameOf(type: "currency" | "region" | "language", code: string, locale: string): string {
  for (const l of [locale, "en"]) {
    try {
      const name = new Intl.DisplayNames([l], { type, fallback: "none" }).of(code);
      if (name && name !== code) return name;
    } catch {
      // A browser without this language, or without names of this type.
    }
  }
  return code;
}

/** The sign people write for it, `€`, when it is not its code. */
function signOf(code: string, locale: string): string {
  const parts = new Intl.NumberFormat(locale, {
    style: "currency",
    currency: code,
    currencyDisplay: "narrowSymbol",
  }).formatToParts(1);
  const sign = parts.find((p) => p.type === "currency")?.value ?? code;
  return sign === code ? "" : sign;
}

/** Looked for far more often than the others: first in the list. */
const COMMON_CURRENCIES = ["EUR", "USD", "GBP", "CHF", "CAD", "AUD", "JPY", "CNY", "INR", "BRL"];

function currencyOption(code: string, locale: string): Option {
  const sign = signOf(code, locale);
  return {
    value: code,
    label: capital(nameOf("currency", code, locale), locale),
    hint: sign ? `${code} · ${sign}` : code,
    keywords: nameOf("currency", code, "en"),
  };
}

/** Those whose rate is known, by name, and the name of each. */
export function ratedOptions(locale: string): { names: Map<string, string>; options: Option[] } {
  const options = RATED.map((code) => currencyOption(code, locale)).sort((a, b) =>
    a.label.localeCompare(b.label, locale),
  );
  return { names: new Map(options.map((o) => [o.value, o.label])), options };
}

/** The currencies, the usual ones first, then by name: "Euro" and, under it, "EUR · €". */
export function currencyOptions(
  current: string | null,
  locale: string,
  groups: { common: string; others: string },
): OptionData {
  const option = (code: string) => currencyOption(code, locale);
  const byName = (a: Option, b: Option) => a.label.localeCompare(b.label, locale);
  // One saved before and no longer in use stays readable.
  const old = current && !currencies.includes(current) ? [current] : [];
  const others = [...old, ...currencies.filter((c) => !COMMON_CURRENCIES.includes(c))];
  return [
    { group: groups.common, items: COMMON_CURRENCIES.map(option) },
    { group: groups.others, items: others.map(option).sort(byName) },
  ];
}

/** The countries and territories, by name, with their code. */
export function countryOptions(current: string | null, locale: string): Option[] {
  const old = current && !countries.includes(current) ? [current] : [];
  return [...old, ...countries]
    .map((code) => ({
      value: code,
      label: nameOf("region", code, locale),
      hint: code,
      keywords: nameOf("region", code, "en"),
    }))
    .sort((a, b) => a.label.localeCompare(b.label, locale));
}

/** The languages people speak, by name, with the name each has among its own. */
export function languageOptions(locale: string): Option[] {
  return languages
    .map(({ code, name, own }: { code: string; name: string; own?: string }) => ({
      value: code,
      label: capital(
        nameOf("language", code, locale) === code ? name : nameOf("language", code, locale),
        locale,
      ),
      hint: own ?? name,
      keywords: `${name} ${code}`,
    }))
    .sort((a, b) => a.label.localeCompare(b.label, locale));
}

/** The regions of S3, and `auto`, which Cloudflare R2 asks for. */
export const regionOptions: Option[] = regions.map((r) => ({ value: r.id, label: r.id, hint: r.name }));
