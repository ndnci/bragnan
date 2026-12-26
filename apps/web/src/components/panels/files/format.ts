import { isEditable } from "@bragnan/client/edit";

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
const IN_ENGLISH = ["B", "KB", "MB", "GB", "TB"];

/** The language of the page. */
const pageLanguage = () => (typeof document === "undefined" ? "" : document.documentElement.lang) || "en";

/**
 * Human-readable size with binary units (what file managers show), with the number and the unit of the
 * language: “1.5 MB”, « 1,5 Mo ».
 */
export function formatBytes(n: number, language = pageLanguage()): string {
  let v = n;
  let i = 0;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i += 1;
  }
  const maximumFractionDigits = i > 0 && v < 10 ? 1 : 0;
  // English has “kB” and “byte” there, which file managers do not say.
  if (language.startsWith("en"))
    return `${v.toLocaleString("en", { maximumFractionDigits, useGrouping: false })} ${IN_ENGLISH[i]}`;
  return new Intl.NumberFormat(language, {
    style: "unit",
    unit: UNITS[i],
    // The short one of a byte is a whole word.
    unitDisplay: i === 0 ? "narrow" : "short",
    maximumFractionDigits,
  }).format(v);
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
