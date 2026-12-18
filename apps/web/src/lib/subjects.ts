/**
 * Subjects of the inbox (ADR-0068): every message the assistant sends belongs to one, an
 * automation or a theme, so job applications and stock alerts never mix.
 */

/** The themes, in the order the server knows them. */
export const THEMES = [
  "approvals",
  "reminders",
  "tasks",
  "people",
  "files",
  "apps",
  "github",
  "system",
  "general",
] as const;

export type Theme = (typeof THEMES)[number];

type Named = { key: string; name?: string | null };
type Translator = (key: string) => string;

/** The theme of a subject, or `null` for an automation's own subject. */
export function themeOf(s: { key: string }): Theme | null {
  if (s.key.startsWith("automation:")) return null;
  return (THEMES as readonly string[]).includes(s.key) ? (s.key as Theme) : "general";
}

/** A subject's name: its automation's, or its theme's in the person's language. */
export function subjectName(s: Named, t: Translator): string {
  const theme = themeOf(s);
  if (theme === null) return s.name?.trim() || t("themes.general");
  return t(`themes.${theme}`);
}

/** The digest hours to choose from, as `HH:00` labels with their value. */
export function digestHours(): { value: string; label: string }[] {
  return Array.from({ length: 24 }, (_, h) => ({
    value: String(h),
    label: `${String(h).padStart(2, "0")}:00`,
  }));
}

/**
 * The time a new reminder starts at, as a `datetime-local` value: tomorrow at 09:00 in the
 * person's time zone (`today` is their local date, `YYYY-MM-DD`).
 */
export function defaultReminderTime(today: string): string {
  const [y = 1970, m = 1, d = 1] = today.split("-").map(Number);
  const next = new Date(Date.UTC(y, m - 1, d + 1));
  return `${next.toISOString().slice(0, 10)}T09:00`;
}

/**
 * The preview line of a subject: its latest message's title, or the start of its text when the
 * title only repeats the subject's name (an automation's results are titled with its name).
 */
export function subjectPreview(
  s: { last_title?: string | null; last_body?: string | null },
  name: string,
): string {
  const title = s.last_title?.trim() ?? "";
  const body = s.last_body?.trim() ?? "";
  if (body && (!title || title === name)) return body.replace(/\s+/g, " ");
  return title;
}
