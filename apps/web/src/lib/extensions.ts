/** File extensions people sort by, in groups; another one can be typed. */
export const EXTENSIONS = {
  documents: ["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "epub", "pages"],
  tables: ["xls", "xlsx", "ods", "csv", "tsv", "numbers"],
  slides: ["ppt", "pptx", "odp", "key"],
  images: ["jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "svg", "tiff", "bmp", "psd", "raw"],
  audio: ["mp3", "m4a", "wav", "flac", "ogg", "opus", "aac"],
  video: ["mp4", "mov", "mkv", "webm", "avi", "m4v"],
  archives: ["zip", "7z", "rar", "tar", "gz", "iso"],
  data: ["json", "xml", "yaml", "sql", "html", "ics", "vcf", "eml"],
} as const;

export type ExtensionGroup = keyof typeof EXTENSIONS;

/** `.PDF` and `pdf` are the same extension. */
export const cleanExtension = (text: string) => text.trim().replace(/^\.+/, "").toLowerCase();
