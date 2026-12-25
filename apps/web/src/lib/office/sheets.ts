// Pieces of patterns. cspell:ignore ymdhs idden
import type JSZip from "jszip";

/** A sheet of an Excel file, as text: what its cells show. */
export interface Sheet {
  name: string;
  /** The rows up to `MOST_ROWS`, each as long as its last cell. */
  rows: Cell[][];
  /** How many rows it has in the file. */
  total: number;
  /** It is read from the right. */
  fromRight: boolean;
}

export interface Cell {
  text: string;
  /** A number or a date: aligned as numbers are. */
  number: boolean;
  bold: boolean;
}

export const MOST_ROWS = 300;
const MOST_COLUMNS = 60;
const MOST_SHEETS = 30;
/** What one part may inflate to: a preview is for the eyes, not for a million cells. */
const MOST_TEXT = 40 * 1024 * 1024;

const EMPTY: Cell = { text: "", number: false, bold: false };

/** Formats of Excel that have a number and no text in the file. */
const BUILT_IN: Record<number, string> = {
  1: "0",
  2: "0.00",
  3: "#,##0",
  4: "#,##0.00",
  9: "0%",
  10: "0.00%",
  14: "yyyy-mm-dd",
  15: "d-mmm-yy",
  16: "d-mmm",
  17: "mmm-yy",
  18: "h:mm",
  19: "h:mm:ss",
  20: "h:mm",
  21: "h:mm:ss",
  22: "yyyy-mm-dd h:mm",
};

/** `BC12` as a column counted from 0. */
export function columnOf(name: string): number {
  let n = 0;
  for (const c of name) {
    const code = c.charCodeAt(0) - 64;
    if (code < 1 || code > 26) break;
    n = n * 26 + code;
  }
  return n - 1;
}

/** `0` as `A`, `27` as `AB`. */
export function columnName(index: number): string {
  let out = "";
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) {
    out = String.fromCharCode(65 + ((n - 1) % 26)) + out;
  }
  return out;
}

/** The parts of a format that are text (`"€"`, `\ `), and the rest. */
function pieces(format: string): { before: string; pattern: string; after: string } {
  // The first of `positive;negative;zero;text`, without its colours and conditions.
  let before = "";
  let pattern = "";
  let after = "";
  const put = (text: string) => {
    if (pattern) after += text;
    else before += text;
  };
  for (let i = 0; i < format.length; i += 1) {
    const c = format[i]!;
    if (c === ";") break;
    if (c === '"') {
      const end = format.indexOf('"', i + 1);
      put(format.slice(i + 1, end < 0 ? undefined : end));
      if (end < 0) break;
      i = end;
    } else if (c === "\\") {
      put(format[i + 1] ?? "");
      i += 1;
    } else if (c === "_" || c === "*") {
      i += 1;
    } else if (c === "[") {
      const end = format.indexOf("]", i);
      if (end < 0) break;
      const currency = /^\[\$([^-\]]*)/.exec(format.slice(i, end + 1));
      if (currency) put(currency[1]!);
      i = end;
    } else if (/[$€£¥ \u00a0]/.test(c)) put(c);
    else pattern += c;
  }
  return { before, pattern, after };
}

/** A number as its cell shows it, with the signs of the person's language. */
export function shown(value: number, format: string, locale: string, from1904 = false): string {
  const { before, pattern, after } = pieces(format);
  const plain = pattern.toLowerCase();
  if (/[ymdhs]/.test(plain) && !/[0#?]/.test(plain)) {
    const days = value + (from1904 ? 1462 : 0);
    // The day 0 of Excel is the 30th of December 1899, since it counts a 29th of February 1900 that never was.
    const at = new Date(Math.round((days - 25569) * 86_400_000));
    if (Number.isNaN(at.getTime())) return String(value);
    const date = /[yd]/.test(plain);
    const time = /[hs]/.test(plain);
    return new Intl.DateTimeFormat(locale, {
      timeZone: "UTC",
      ...(date ? { dateStyle: "medium" as const } : {}),
      ...(time ? { timeStyle: "short" as const } : {}),
    }).format(at);
  }
  if (!/[0#?]/.test(pattern)) {
    return new Intl.NumberFormat(locale, { maximumFractionDigits: 10, useGrouping: false }).format(value);
  }
  const decimals = /\.([0#?]+)/.exec(pattern)?.[1] ?? "";
  const percent = pattern.includes("%");
  const number = new Intl.NumberFormat(locale, {
    style: percent ? "percent" : "decimal",
    minimumFractionDigits: Math.min(20, decimals.replace(/[^0]/g, "").length),
    maximumFractionDigits: Math.min(20, decimals.length),
    useGrouping: pattern.includes(","),
  }).format(value);
  return `${before}${number}${after}`;
}

function xml(text: string): Document {
  const doc = new DOMParser().parseFromString(text, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) throw new Error("not XML");
  return doc;
}

/** The elements of a name, whatever the prefix of its namespace. */
const all = (from: Document | Element, name: string) => Array.from(from.getElementsByTagNameNS("*", name));

async function part(zip: JSZip, path: string): Promise<Document | null> {
  const text = await zip.file(path.replace(/^\//, ""))?.async("string");
  if (text === undefined) return null;
  if (text.length > MOST_TEXT) throw new Error("too large");
  return xml(text);
}

/** The words of a text: its pieces, without how they are said in Japanese. */
const words = (e: Element) =>
  all(e, "t")
    .filter((t) => t.parentElement?.localName !== "rPh")
    .map((t) => t.textContent ?? "")
    .join("");

interface Style {
  format: string;
  bold: boolean;
}

function styles(doc: Document | null): Style[] {
  if (!doc) return [];
  const own = new Map(
    all(doc, "numFmt").map((f) => [Number(f.getAttribute("numFmtId")), f.getAttribute("formatCode") ?? ""]),
  );
  const fonts = all(doc, "fonts")[0];
  const bold = fonts
    ? all(fonts, "font").map((f) => all(f, "b").some((b) => b.getAttribute("val") !== "0"))
    : [];
  const cells = all(doc, "cellXfs")[0];
  return cells
    ? all(cells, "xf").map((x) => {
        const id = Number(x.getAttribute("numFmtId"));
        return {
          format: own.get(id) ?? BUILT_IN[id] ?? "General",
          bold: bold[Number(x.getAttribute("fontId"))] ?? false,
        };
      })
    : [];
}

/** The sheets of an Excel file. Text only comes out of it: nothing of the file is put in the page as it is. */
export async function readSheets(zip: JSZip, locale: string): Promise<Sheet[]> {
  const workbook = await part(zip, "xl/workbook.xml");
  if (!workbook) throw new Error("not an Excel file");
  const links = await part(zip, "xl/_rels/workbook.xml.rels");
  const paths = new Map(
    (links ? all(links, "Relationship") : []).map((r) => {
      const target = r.getAttribute("Target") ?? "";
      return [r.getAttribute("Id") ?? "", target.startsWith("/") ? target : `xl/${target}`];
    }),
  );
  const shared = await part(zip, "xl/sharedStrings.xml");
  const texts = shared ? all(shared, "si").map(words) : [];
  const looks = styles(await part(zip, "xl/styles.xml"));
  const from1904 = all(workbook, "workbookPr").some((p) =>
    /^(1|true)$/.test(p.getAttribute("date1904") ?? ""),
  );

  const cell = (c: Element): Cell => {
    const look = looks[Number(c.getAttribute("s") ?? 0)];
    const bold = look?.bold ?? false;
    const kind = c.getAttribute("t") ?? "n";
    if (kind === "inlineStr") return { text: words(c), number: false, bold };
    const value = all(c, "v")[0]?.textContent ?? "";
    if (value === "") return { ...EMPTY, bold };
    if (kind === "s") return { text: texts[Number(value)] ?? "", number: false, bold };
    if (kind === "b") return { text: value === "1" ? "TRUE" : "FALSE", number: false, bold };
    const n = Number(value);
    if (kind !== "n" || Number.isNaN(n)) return { text: value, number: false, bold };
    return { text: shown(n, look?.format ?? "General", locale, from1904), number: true, bold };
  };

  const out: Sheet[] = [];
  for (const s of all(workbook, "sheet").slice(0, MOST_SHEETS)) {
    if (s.getAttribute("state")?.includes("idden")) continue;
    const id = Array.from(s.attributes).find((a) => a.localName === "id")?.value ?? "";
    const doc = paths.has(id) ? await part(zip, paths.get(id)!) : null;
    // A sheet that is only a chart has no cells.
    if (!doc) continue;
    const lines = all(doc, "row");
    const rows: Cell[][] = [];
    for (const line of lines) {
      const at = Number(line.getAttribute("r") ?? rows.length + 1) - 1;
      if (at >= MOST_ROWS) break;
      while (rows.length < at) rows.push([]);
      const row: Cell[] = [];
      for (const c of all(line, "c")) {
        const name = c.getAttribute("r");
        const column = name ? columnOf(name) : row.length;
        if (column >= MOST_COLUMNS) break;
        while (row.length < column) row.push(EMPTY);
        row.push(cell(c));
      }
      while (row.length > 0 && row[row.length - 1]!.text === "") row.pop();
      rows.push(row);
    }
    while (rows.length > 0 && rows[rows.length - 1]!.length === 0) rows.pop();
    const last = lines[lines.length - 1];
    out.push({
      name: s.getAttribute("name") ?? "",
      rows,
      total: last ? Number(last.getAttribute("r") ?? lines.length) : 0,
      fromRight: all(doc, "sheetView").some((v) => /^(1|true)$/.test(v.getAttribute("rightToLeft") ?? "")),
    });
  }
  return out;
}
