import { isEditable } from "@bragnan/client/edit";

/** Human-readable size with binary units (what file managers show). */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v >= 10 ? Math.round(v) : Math.round(v * 10) / 10} ${units[i]}`;
}

/** The files of Office shown in the app (ADR-0162), by the last word of their type. */
const OFFICE = {
  "wordprocessingml.document": "word",
  "spreadsheetml.sheet": "sheets",
  "presentationml.presentation": "slides",
} as const;

export type OfficeKind = (typeof OFFICE)[keyof typeof OFFICE];

/** Which of the three a file is; none for the others, those of before 2007 included. */
export function officeKind(mime: string): OfficeKind | null {
  const kind = mime.split("officedocument.")[1] as keyof typeof OFFICE | undefined;
  return (kind && OFFICE[kind]) ?? null;
}

/** How a file can be previewed inside the app. */
export function previewKind(
  mime: string,
  name = "",
): "image" | "video" | "audio" | "pdf" | "text" | "scene" | "office" | null {
  // A 3D model, or a scene the assistant wrote (ADR-0112).
  if (mime.startsWith("model/") || name.toLowerCase().endsWith(".scene.json")) return "scene";
  // A drawing in SVG can hold a program: its text is shown, never the drawing.
  if (isEditable(mime)) return "text";
  if (mime.startsWith("image/")) return "image";
  if (mime.startsWith("video/")) return "video";
  if (mime.startsWith("audio/")) return "audio";
  if (mime === "application/pdf") return "pdf";
  if (officeKind(mime)) return "office";
  return null;
}

/** Full paths ("Docs / Inner") of folders, sorted, for folder pickers. */
export function folderPaths(
  folders: { id: string; name: string; parent_id?: string | null }[],
): { value: string; label: string }[] {
  const byId = new Map(folders.map((d) => [d.id, d]));
  const path = (id: string): string => {
    const parts: string[] = [];
    let cur = byId.get(id);
    for (let i = 0; cur && i < 64; i += 1) {
      parts.unshift(cur.name);
      cur = cur.parent_id ? byId.get(cur.parent_id) : undefined;
    }
    return parts.join(" / ");
  };
  return folders
    .map((d) => ({ value: d.id, label: path(d.id) }))
    .sort((a, b) => a.label.localeCompare(b.label));
}
