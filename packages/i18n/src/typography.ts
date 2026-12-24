// How a language writes its signs, whatever a translator typed: one place for scripts/translate.mjs, which runs this file
// as it is, and for the test of the catalogs.

/** A space that never ends a line. */
const STUCK = "\u00a0";

/** French: a curved apostrophe, its own quotation marks, and a space that stays with the sign it goes with. */
function french(text: string): string {
  return (
    text
      .replace(/(?<=\p{L})'(?=\p{L})/gu, "’")
      // "::" begins a number format, not a sign of the sentence.
      .replace(/(?<=\S)[ \u202f](?=[:;?!»](?!:))/gu, STUCK)
      .replace(/“([^“”]*)”/gu, "« $1 »")
      .replace(/(?<=\S)[ \u202f](?=»)/gu, STUCK)
      .replace(/«[ \u202f]?(?=[^\s\u00a0])/gu, `«${STUCK}`)
  );
}

/**
 * Armenian: a sentence ends with ։, which looks like a colon. Where the English has a colon of its own, a
 * translation has one at the same kind of place: before a capital, before a quotation, or at the very end.
 */
function armenian(text: string, english: string): string {
  return text.replace(/(?<=[\u0531-\u0587»)}]):(?=\s|$)/gu, (sign, at: number) => {
    if (!english.includes(":")) return "։";
    const after = text.slice(at + 1).trimStart();
    if (after === "") return /:\s*$/.test(english) ? sign : "։";
    if (after.startsWith("«")) return /:\s+["“]/.test(english) ? sign : "։";
    if (/^[\u0531-\u0556]/u.test(after)) return /:\s+\p{Lu}/u.test(english) ? sign : "։";
    return sign;
  });
}

/** The quotation marks of a language, for those whose texts are written with them. French has its own rule above. */
const MARKS: Record<string, [string, string]> = {
  ar: ["“", "”"],
  az: ["“", "”"],
  da: ["“", "”"],
  de: ["„", "“"],
  es: ["«", "»"],
  fi: ["”", "”"],
  hi: ["“", "”"],
  hy: ["«", "»"],
  it: ["«", "»"],
  ja: ["「", "」"],
  ka: ["„", "“"],
  ko: ["“", "”"],
  nb: ["«", "»"],
  nl: ["“", "”"],
  pt: ["“", "”"],
  ru: ["«", "»"],
  sv: ["”", "”"],
  tr: ["“", "”"],
  uk: ["«", "»"],
  zh: ["“", "”"],
};

/** One pair of marks for the whole text. What is quoted inside «…» keeps marks of its own. */
function marks(text: string, [open, close]: [string, string]): string {
  return text.replace(/«([^«»]*)»|["“„”]([^"“”„«»]*)["”“]/gu, (all, angled?: string, other?: string) =>
    angled !== undefined && open === "«" ? all : `${open}${angled ?? other}${close}`,
  );
}

/** The text as its language writes it. */
export function typography(code: string, text: string, english = ""): string {
  if (code === "fr") return french(text);
  const own = MARKS[code];
  const written = own ? marks(text, own) : text;
  if (code === "hy") return armenian(written, english);
  // The apostrophe inside a Ukrainian word.
  return code === "uk" ? written.replace(/(?<=\p{L})'(?=\p{L})/gu, "’") : written;
}
