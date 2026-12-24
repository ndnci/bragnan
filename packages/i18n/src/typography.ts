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

/** Armenian: a sentence ends with ։, which looks like a colon. A text whose English has a colon keeps its own. */
function armenian(text: string, english: string): string {
  return english.includes(":") ? text : text.replace(/(?<=[\u0531-\u0587»)}]):(?=\s|$)/gu, "։");
}

/** The text as its language writes it. */
export function typography(code: string, text: string, english = ""): string {
  if (code === "fr") return french(text);
  if (code === "hy") return armenian(text, english);
  return text;
}
