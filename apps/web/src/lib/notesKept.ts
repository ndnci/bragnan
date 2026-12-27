/**
 * The notes of the versions already translated or summed up in this browser: opening them again asks nothing of a
 * model. The notes of a published version do not change.
 */
const KEY = "bragnan.updates.notes";
/** The ones read longest ago go first. */
export const KEPT = 12;

export type NotesAs = "translation" | "summary";
type Kept = { of: string; text: string }[];

const nameOf = (version: string, as: NotesAs, locale: string) => `${version}/${as}/${locale}`;

function read(): Kept {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(kept)
      ? kept.filter((k): k is Kept[number] => typeof k?.of === "string" && typeof k?.text === "string")
      : [];
  } catch {
    return [];
  }
}

export function keptNotes(version: string, as: NotesAs, locale: string): string | null {
  const name = nameOf(version, as, locale);
  return read().find((k) => k.of === name)?.text ?? null;
}

export function keepNotes(version: string, as: NotesAs, locale: string, text: string) {
  const name = nameOf(version, as, locale);
  try {
    localStorage.setItem(
      KEY,
      JSON.stringify([...read().filter((k) => k.of !== name), { of: name, text }].slice(-KEPT)),
    );
  } catch {
    // No storage here: it is asked again the next time.
  }
}
