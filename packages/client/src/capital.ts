/**
 * A text with the capital its language starts a title with. Georgian has none: its capitals are for whole
 * words, and one alone at the start of a word is a mistake that few fonts draw.
 */
export function capital(text: string, locale?: string): string {
  const [first = "", ...rest] = text;
  return /[\u10d0-\u10ff]/.test(first) ? text : first.toLocaleUpperCase(locale) + rest.join("");
}
