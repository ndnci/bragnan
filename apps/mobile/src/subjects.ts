/** Subjects of the inbox (ADR-0068): one per automation, or a theme named by the app. */
import { Linking } from "react-native";
import type { useRouter } from "expo-router";

type Router = ReturnType<typeof useRouter>;
import type { IconName } from "./ui/icons";

const THEMES = {
  approvals: "ask",
  reminders: "clock",
  tasks: "tasks",
  people: "people",
  files: "files",
  apps: "apps",
  github: "github",
  system: "settings",
  general: "inbox",
} as const satisfies Record<string, IconName>;

const themeOf = (key: string) => (key in THEMES ? (key as keyof typeof THEMES) : "general");

/** What a subject is about, at a glance; a program that watches something has its own. */
export function subjectIcon(s: { key: string; purpose?: string | null }): IconName {
  if (s.key.startsWith("automation:")) return s.purpose === "alert" ? "alert" : "spark";
  return THEMES[themeOf(s.key)];
}

/** A subject's name: its automation's, or its theme's in the person's language. */
export function subjectName(s: { key: string; name?: string | null }, t: (key: string) => string): string {
  if (s.key.startsWith("automation:")) return s.name?.trim() || t("themes.general");
  return t(`themes.${themeOf(s.key)}`);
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

/** Where a message leads on the phone, when there is a screen for what it is about; an issue on GitHub opens there. */
export function wayTo(about: {
  kind?: string;
  id?: string;
  url?: string;
}): ((router: Router) => void) | null {
  const { kind, id, url } = about;
  if (kind === "task" || kind === "goal") return (r) => r.push("/tasks");
  if (kind === "table" && id) return (r) => r.push({ pathname: "/table/[id]", params: { id } });
  if (kind === "page" && id) return (r) => r.push({ pathname: "/page/[id]", params: { id } });
  if (kind === "home" && id) return (r) => r.push({ pathname: "/home", params: { id } });
  if (kind === "thread" && id) return (r) => r.push({ pathname: "/thread/[id]", params: { id } });
  if (kind === "file" && id) return (r) => r.push({ pathname: "/file/notes/[id]", params: { id } });
  if (kind === "inbox_subject" && id) return (r) => r.push({ pathname: "/subject/[id]", params: { id } });
  if (kind === "memory") return (r) => r.push("/memory");
  if (kind === "health") return (r) => r.push("/health");
  if (kind === "proposal") return (r) => r.push("/inbox");
  if (kind === "settings" && id === "people") return (r) => r.push("/spaces");
  if (kind === "settings" && id?.startsWith("import")) return (r) => r.push("/import");
  if (kind === "github" && url?.startsWith("https://"))
    return () => void Linking.openURL(url).catch(() => undefined);
  return null;
}
