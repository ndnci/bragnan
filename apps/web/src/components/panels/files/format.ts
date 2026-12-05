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

/** How a file can be previewed inside the app. */
export function previewKind(mime: string): "image" | "video" | "audio" | "pdf" | "text" | null {
  if (mime === "image/svg+xml") return null;
  if (mime.startsWith("image/")) return "image";
  if (mime.startsWith("video/")) return "video";
  if (mime.startsWith("audio/")) return "audio";
  if (mime === "application/pdf") return "pdf";
  if (mime === "text/plain" || mime === "text/markdown" || mime === "text/csv") return "text";
  return null;
}
