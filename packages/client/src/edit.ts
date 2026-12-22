/**
 * Editing a text file in place (ADR-0110): what can be edited, how it is read from its bytes and
 * written back without changing what the person did not touch, and the few keys a code editor adds.
 * The web and the phone share it.
 */

/** The largest file edited in place, in bytes (`MAX_EDIT_BYTES` of the server). */
export const MAX_EDIT_BYTES = 1024 * 1024;

/** Whether a type, found by the server from the content, is a text people can edit. */
export function isEditable(mime: string): boolean {
  return mime.startsWith("text/") || ["application/json", "application/xml", "image/svg+xml"].includes(mime);
}

export interface Opened {
  /** The text, its lines ended by `\n` alone. */
  text: string;
  /** How the file ends its lines, and whether it starts with a byte order mark: kept on saving. */
  crlf: boolean;
  bom: boolean;
}

const BOM = "\uFEFF";

/** The text of a file, or null when it is not UTF-8: saving it back would damage it. */
export function openText(bytes: Uint8Array): Opened | null {
  // Looked for in the bytes: decoders do not agree on whether they leave the mark in the text.
  const bom = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bom ? bytes.subarray(3) : bytes);
  } catch {
    return null;
  }
  const crlf = text.includes("\r\n");
  return { text: text.replace(/\r\n?/g, "\n"), crlf, bom };
}

/** What to save: the text as it is edited, with the line ends and the mark of the file. */
export function savedText({ text, crlf, bom }: Opened): string {
  return (bom ? BOM : "") + (crlf ? text.replace(/\n/g, "\r\n") : text);
}

export type EditKind = "text" | "markdown" | "code";

/** Languages by extension, as the colours know them (`highlight`). */
export const LANGUAGES: Record<string, string> = {
  bash: "bash",
  c: "c",
  cc: "cpp",
  cfg: "ini",
  cjs: "javascript",
  conf: "ini",
  cpp: "cpp",
  cs: "csharp",
  css: "css",
  diff: "diff",
  env: "ini",
  go: "go",
  gql: "graphql",
  graphql: "graphql",
  h: "c",
  hpp: "cpp",
  htm: "xml",
  html: "xml",
  ini: "ini",
  java: "java",
  js: "javascript",
  json: "json",
  jsonc: "json",
  jsx: "javascript",
  kt: "kotlin",
  kts: "kotlin",
  less: "less",
  lua: "lua",
  mjs: "javascript",
  mk: "makefile",
  patch: "diff",
  php: "php",
  pl: "perl",
  properties: "ini",
  py: "python",
  r: "r",
  rb: "ruby",
  rs: "rust",
  scss: "scss",
  sh: "bash",
  sql: "sql",
  svg: "xml",
  swift: "swift",
  toml: "ini",
  ts: "typescript",
  tsx: "typescript",
  vue: "xml",
  xml: "xml",
  yaml: "yaml",
  yml: "yaml",
  zsh: "bash",
};

/** Files known by their whole name. */
const NAMES: Record<string, string> = { makefile: "makefile", ".bashrc": "bash", ".profile": "bash" };

/** Code or data without colours of its own: its lines are numbered and never wrapped. */
const PLAIN_CODE = new Set(["csv", "tsv", "ics", "vcf", "dockerfile", "gitignore", "editorconfig", "lock"]);

const LANGUAGE_OF_TYPE: Record<string, string> = {
  "application/json": "json",
  "application/xml": "xml",
  "image/svg+xml": "xml",
  "text/html": "xml",
  "text/css": "css",
  "text/javascript": "javascript",
};

/** How a file is edited: as text, as Markdown with its result beside, or as code. */
export function editKind(name: string, mime: string): { kind: EditKind; lang: string } {
  const lower = name.toLowerCase();
  const ext = lower.split(".").pop() ?? "";
  if (mime === "text/markdown" || ext === "md" || ext === "markdown") return { kind: "markdown", lang: "" };
  // `.env.local`, `.env.production`…
  const lang = NAMES[lower] ?? (/^\.env(\.|$)/.test(lower) ? "ini" : undefined);
  if (lang) return { kind: "code", lang };
  // A name without a dot has no extension: "go" is a note, not a program.
  const byName = lower.includes(".") ? LANGUAGES[ext] : undefined;
  if (byName) return { kind: "code", lang: byName };
  if (PLAIN_CODE.has(ext)) return { kind: "code", lang: "" };
  const byType = LANGUAGE_OF_TYPE[mime];
  return byType ? { kind: "code", lang: byType } : { kind: "text", lang: "" };
}

/** A change to make in a text: what goes in place of `from`…`to`, and what is selected after. */
export interface Change {
  from: number;
  to: number;
  insert: string;
  select: [number, number];
}

/** What one step of indentation is in this text: a tab, or two or four spaces. */
export function indentUnit(text: string): string {
  let two = 0;
  let four = 0;
  for (const line of text.split("\n", 500)) {
    if (line.startsWith("\t")) return "\t";
    const spaces = /^ +(?=\S)/.exec(line)?.[0].length ?? 0;
    if (spaces === 0) continue;
    if (spaces % 4 === 0) four += 1;
    else if (spaces % 2 === 0) two += 1;
  }
  return four > two ? "    " : "  ";
}

const lineStart = (text: string, at: number) => (at === 0 ? 0 : text.lastIndexOf("\n", at - 1) + 1);

/** Tab: a step of indentation where the cursor is, or before every line of the selection. */
export function indent(text: string, start: number, end: number, unit: string): Change {
  if (!text.slice(start, end).includes("\n")) {
    const at = start + unit.length;
    return { from: start, to: end, insert: unit, select: [at, at] };
  }
  const from = lineStart(text, start);
  // A selection that ends at the start of a line does not hold that line.
  const to = text[end - 1] === "\n" ? end - 1 : end;
  const lines = text.slice(from, to).split("\n");
  const insert = lines.map((line) => (line ? unit + line : line)).join("\n");
  const first = lines[0] ? unit.length : 0;
  return {
    from,
    to,
    insert,
    select: [start === from ? from : start + first, end + insert.length - (to - from)],
  };
}

/** Shift+Tab: a step less before every line of the selection, or null when there is none to take. */
export function outdent(text: string, start: number, end: number, unit: string): Change | null {
  const from = lineStart(text, start);
  const last = end > start && text[end - 1] === "\n" ? end - 1 : end;
  const close = text.indexOf("\n", last);
  const to = close === -1 ? text.length : close;
  const step = new RegExp(`^(?:\\t| {1,${unit === "\t" ? 4 : unit.length}})`);
  const lines = text.slice(from, to).split("\n");
  const less = lines.map((line) => line.replace(step, ""));
  const insert = less.join("\n");
  const taken = to - from - insert.length;
  if (taken === 0) return null;
  const first = (lines[0]?.length ?? 0) - (less[0]?.length ?? 0);
  const begin = Math.max(from, start - first);
  return { from, to, insert, select: [begin, Math.max(begin, end - taken)] };
}

/** Enter: the new line starts where the one before it does. */
export function newLine(text: string, start: number, end: number): Change {
  const before = text.slice(lineStart(text, start), start);
  const insert = `\n${/^[ \t]*/.exec(before)?.[0] ?? ""}`;
  const at = start + insert.length;
  return { from: start, to: end, insert, select: [at, at] };
}

/** Where a position is, as people count: from 1. */
export function place(text: string, at: number): { line: number; column: number } {
  let line = 1;
  for (let i = text.indexOf("\n"); i !== -1 && i < at; i = text.indexOf("\n", i + 1)) line += 1;
  return { line, column: at - lineStart(text, at) + 1 };
}
