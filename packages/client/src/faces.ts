// What shows a person who has no picture, the same on the web and on the phone (ADR-0067).

/** The drawn avatars, five feminine then five masculine; the server accepts the same ids. */
export const DRAWN = ["f1", "f2", "f3", "f4", "f5", "m1", "m2", "m3", "m4", "m5"] as const;
export type DrawnId = (typeof DRAWN)[number];

export function isDrawn(id: string | null | undefined): id is DrawnId {
  return (DRAWN as readonly string[]).includes(id ?? "");
}

/** The first letters of the first and last words of a name: "Ada Lovelace" gives "AL". */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const first = (w: string | undefined) => (w ? (Array.from(w)[0] ?? "") : "");
  const letters = words.length > 1 ? first(words[0]) + first(words.at(-1)) : first(words[0]);
  return letters.toLocaleUpperCase() || "?";
}
