// Every language in its own name, on purpose. cspell:disable
// Shared locale definitions for web, mobile and extension. The server has the same list
// (crates/core/src/locale.rs); each one has its catalogs in messages/.
export const locales = [
  "en",
  "fr",
  "es",
  "it",
  "de",
  "nl",
  "pt",
  "sv",
  "da",
  "nb",
  "fi",
  "zh",
  "ja",
  "ko",
  "ar",
  "hi",
  "az",
  "hy",
  "ka",
  "tr",
  "ru",
  "uk",
] as const;
export type Locale = (typeof locales)[number];
export const defaultLocale: Locale = "en";

export const localeNames: Record<Locale, string> = {
  en: "English",
  fr: "Français",
  es: "Español",
  it: "Italiano",
  de: "Deutsch",
  nl: "Nederlands",
  pt: "Português",
  sv: "Svenska",
  da: "Dansk",
  nb: "Norsk bokmål",
  fi: "Suomi",
  zh: "简体中文",
  ja: "日本語",
  ko: "한국어",
  ar: "العربية",
  hi: "हिन्दी",
  az: "Azərbaycanca",
  hy: "Հայերեն",
  ka: "ქართული",
  tr: "Türkçe",
  ru: "Русский",
  uk: "Українська",
};

export function isLocale(value: unknown): value is Locale {
  return typeof value === "string" && (locales as readonly string[]).includes(value);
}

/** The direction a language is read in, as the `dir` of HTML. */
export function direction(locale: string): "ltr" | "rtl" {
  return locale === "ar" ? "rtl" : "ltr";
}

/** The supported language of a BCP 47 tag ("pt-BR", "nn"), if there is one. */
export function localeOf(tag: string | null | undefined): Locale | undefined {
  const base = tag?.toLowerCase().split(/[-_]/)[0];
  // Norwegian is written in two ways and has an older common code: one catalog serves the three.
  const code = base === "no" || base === "nn" ? "nb" : base;
  return isLocale(code) ? code : undefined;
}

/** Picks the best supported locale from an Accept-Language header value. */
export function negotiateLocale(acceptLanguage: string | null | undefined): Locale {
  if (!acceptLanguage) return defaultLocale;
  const ranked = acceptLanguage
    .split(",")
    .map((part) => {
      const [tag = "", ...params] = part.trim().split(";");
      const q = params.map((p) => p.trim()).find((p) => p.startsWith("q="));
      return { tag, q: q ? Number(q.slice(2)) || 0 : 1 };
    })
    .sort((a, b) => b.q - a.q);
  for (const { tag } of ranked) {
    const locale = localeOf(tag);
    if (locale) return locale;
  }
  return defaultLocale;
}
