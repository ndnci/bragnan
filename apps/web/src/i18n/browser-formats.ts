import type { Locale } from "@bragnan/i18n";

/**
 * The formats of these languages are missing from Chromium, which writes them in English, or as "-2 h",
 * while the server writes them right. FormatJS brings them, to the browsers that need it only.
 */
const formatData = {
  az: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/az.js"),
      import("@formatjs/intl-datetimeformat/locale-data/az.js"),
      import("@formatjs/intl-relativetimeformat/locale-data/az.js"),
      import("@formatjs/intl-listformat/locale-data/az.js"),
      import("@formatjs/intl-displaynames/locale-data/az.js"),
      import("@formatjs/intl-pluralrules/locale-data/az.js"),
    ]),
  hy: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/hy.js"),
      import("@formatjs/intl-datetimeformat/locale-data/hy.js"),
      import("@formatjs/intl-relativetimeformat/locale-data/hy.js"),
      import("@formatjs/intl-listformat/locale-data/hy.js"),
      import("@formatjs/intl-displaynames/locale-data/hy.js"),
      import("@formatjs/intl-pluralrules/locale-data/hy.js"),
    ]),
  ka: () =>
    Promise.all([
      import("@formatjs/intl-numberformat/locale-data/ka.js"),
      import("@formatjs/intl-datetimeformat/locale-data/ka.js"),
      import("@formatjs/intl-relativetimeformat/locale-data/ka.js"),
      import("@formatjs/intl-listformat/locale-data/ka.js"),
      import("@formatjs/intl-displaynames/locale-data/ka.js"),
      import("@formatjs/intl-pluralrules/locale-data/ka.js"),
    ]),
} satisfies Partial<Record<Locale, () => Promise<unknown>>>;

type Completed = keyof typeof formatData;

const isCompleted = (locale: string): locale is Completed => locale in formatData;

/** `supportedLocalesOf` cannot be trusted: Chromium claims Azerbaijani and writes "7 days". */
const speaks = (locale: string) =>
  new Intl.NumberFormat(locale, { style: "unit", unit: "day", unitDisplay: "long" }).format(7) !== "7 days";

/** What is completed: everything the app writes with. */
const NAMES = [
  "NumberFormat",
  "DateTimeFormat",
  "RelativeTimeFormat",
  "ListFormat",
  "DisplayNames",
  "PluralRules",
] as const;
type Name = (typeof NAMES)[number];

type Format = new (locales?: string | string[], options?: never) => object;

/** Intl's own constructor, except for the completed languages once `complete` has come. */
function completed<T extends object>(native: T, complete: () => object | undefined): T {
  const pick = (target: T, locales: unknown) => {
    const first: unknown = Array.isArray(locales) ? locales[0] : locales;
    return ((typeof first === "string" && isCompleted(first) && complete()) || target) as Format;
  };
  return new Proxy(native, {
    construct: (target, args) => new (pick(target, args[0]))(...(args as [])),
    apply: (target, _self, args: unknown[]) => new (pick(target, args[0]))(...(args as [])),
    // The data files of FormatJS hand their content to `Intl.NumberFormat.__add…`.
    get: (target, key) =>
      Reflect.get((typeof key === "string" && key.startsWith("__") && complete()) || target, key),
  });
}

let formats: Record<Name, object> | undefined;
let native: Pick<typeof Intl, Name> | undefined;

const now = () => Object.fromEntries(NAMES.map((name) => [name, Intl[name]])) as Pick<typeof Intl, Name>;

/**
 * Puts the completed constructors in place, before their data comes: next-intl remembers the ones
 * it finds when it starts, even for a language chosen later without loading the page again, as the
 * demo does.
 */
export function prepareFormats() {
  if (native) return;
  native = now();
  for (const name of NAMES)
    Object.assign(Intl, { [name]: completed(native[name] as object, () => formats?.[name]) });
}

let installed: Promise<void> | undefined;

async function install() {
  prepareFormats();
  const prepared = now();
  // FormatJS writes the digits of its dates with the constructor it finds when it loads, and only
  // the browser's own will do.
  Object.assign(Intl, native);
  const [numbers, dates, relative, lists, names, plurals] = await Promise.all([
    import("@formatjs/intl-numberformat"),
    import("@formatjs/intl-datetimeformat"),
    import("@formatjs/intl-relativetimeformat"),
    import("@formatjs/intl-listformat"),
    import("@formatjs/intl-displaynames"),
    import("@formatjs/intl-pluralrules"),
  ]).finally(() => Object.assign(Intl, prepared));
  const { timeZone } = new Intl.DateTimeFormat().resolvedOptions();
  formats = {
    NumberFormat: numbers.NumberFormat,
    DateTimeFormat: dates.DateTimeFormat,
    RelativeTimeFormat: relative.default,
    ListFormat: lists.default,
    DisplayNames: names.DisplayNames,
    PluralRules: plurals.PluralRules,
  };
  await import("@formatjs/intl-datetimeformat/add-all-tz.js");
  dates.DateTimeFormat.__setDefaultTimeZone(timeZone);
}

const loading = new Map<string, Promise<unknown>>();

/** What to wait for before writing in this language; nothing for most. */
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
