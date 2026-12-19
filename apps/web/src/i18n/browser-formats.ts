import type { Locale } from "@bragnan/i18n";

/**
 * The numbers and dates of these languages are missing from Chromium, which writes them in English
 * while the server writes them right. FormatJS brings them, to the browsers that need it only.
 */
const formatData = {
  az: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/az.js"),
      import("@formatjs/intl-datetimeformat/locale-data/az.js"),
    ]),
  hy: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/hy.js"),
      import("@formatjs/intl-datetimeformat/locale-data/hy.js"),
    ]),
  ka: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/ka.js"),
      import("@formatjs/intl-datetimeformat/locale-data/ka.js"),
    ]),
} satisfies Partial<Record<Locale, () => Promise<unknown>>>;

type Completed = keyof typeof formatData;

const isCompleted = (locale: string): locale is Completed => locale in formatData;

/** `supportedLocalesOf` cannot be trusted: Chromium claims Azerbaijani and writes "7 days". */
const speaks = (locale: string) =>
  new Intl.NumberFormat(locale, { style: "unit", unit: "day", unitDisplay: "long" }).format(7) !== "7 days";

type Format = new (locales?: string | string[], options?: never) => object;

/** Intl's own constructor, except for the completed languages. */
function completed<T extends object>(native: T, complete: object): T {
  const pick = (target: T, locales: unknown) => {
    const first: unknown = Array.isArray(locales) ? locales[0] : locales;
    return (typeof first === "string" && isCompleted(first) ? complete : target) as Format;
  };
  return new Proxy(native, {
    construct: (target, args) => new (pick(target, args[0]))(...(args as [])),
    apply: (target, _self, args: unknown[]) => new (pick(target, args[0]))(...(args as [])),
    // The data files of FormatJS hand their content to `Intl.NumberFormat.__add…`.
    get: (target, key) =>
      Reflect.get(typeof key === "string" && key.startsWith("__") ? complete : target, key),
  });
}

let installed: Promise<void> | undefined;

async function install() {
  const [numbers, dates] = await Promise.all([
    import("@formatjs/intl-numberformat"),
    import("@formatjs/intl-datetimeformat"),
  ]);
  const { timeZone } = new Intl.DateTimeFormat().resolvedOptions();
  Intl.NumberFormat = completed(Intl.NumberFormat, numbers.NumberFormat);
  Intl.DateTimeFormat = completed(Intl.DateTimeFormat, dates.DateTimeFormat);
  await import("@formatjs/intl-datetimeformat/add-all-tz.js");
  dates.DateTimeFormat.__setDefaultTimeZone(timeZone);
}

const loading = new Map<string, Promise<unknown>>();

/** What to wait for before writing numbers and dates in this language; nothing for most. */
export function missingFormats(locale: string): Promise<unknown> | undefined {
  if (!isCompleted(locale)) {
    return undefined;
  }
  let load = loading.get(locale);
  if (!load && !speaks(locale)) {
    installed ??= install();
    // Without the data, the page still works, with numbers and dates in English.
    load = installed.then(formatData[locale]).catch(() => undefined);
    loading.set(locale, load);
  }
  return load;
}
