// Sample text in other languages, on purpose. cspell:ignore equipe Équipe
/** Lowercase, without accents: "Équipe" and "equipe" match. */
export function normalizeSearch(s: string): string {
  return s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
}

/** Every word of the query appears somewhere in the fields. An empty query matches everything. */
export function matchesSearch(query: string, ...fields: (string | null | undefined)[]): boolean {
  const terms = normalizeSearch(query).trim().split(/\s+/).filter(Boolean);
  const text = normalizeSearch(fields.filter(Boolean).join(" "));
  return terms.every((t) => text.includes(t));
}

/** Every string under the given dotted paths of a message catalog (for search keywords). */
export function messageStrings(messages: unknown, paths: readonly string[]): string {
  const strings = (v: unknown): string[] =>
    typeof v === "string" ? [v] : v && typeof v === "object" ? Object.values(v).flatMap(strings) : [];
  return paths
    .flatMap((path) => {
      let v: unknown = messages;
      for (const key of path.split("."))
        v = v && typeof v === "object" ? (v as Record<string, unknown>)[key] : undefined;
      return strings(v);
    })
    .join(" ");
}
