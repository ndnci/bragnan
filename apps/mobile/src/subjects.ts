/** Subjects of the inbox (ADR-0068): one per automation, or a theme named by the app. */

const THEMES = ["approvals", "reminders", "tasks", "people", "files", "apps", "system", "general"];

/** A subject's name: its automation's, or its theme's in the person's language. */
export function subjectName(s: { key: string; name?: string | null }, t: (key: string) => string): string {
  if (s.key.startsWith("automation:")) return s.name?.trim() || t("themes.general");
  return t(`themes.${THEMES.includes(s.key) ? s.key : "general"}`);
}

/** `08:00` for 8. */
export function hourLabel(h: number): string {
  return `${String(h).padStart(2, "0")}:00`;
}

/** The latest message's title, or the start of its text when the title only repeats the name. */
export function subjectPreview(
  s: { last_title?: string | null; last_body?: string | null },
  name: string,
): string {
  const title = s.last_title?.trim() ?? "";
  const body = s.last_body?.trim() ?? "";
  if (body && (!title || title === name)) return body.replace(/\s+/g, " ");
  return title;
}
