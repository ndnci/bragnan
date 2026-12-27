/**
 * Markdown as a tree: what an answer, a README or a changelog says, without a word on how it looks.
 * Each client draws the tree with its own components (the web app with Mantine, the phone with
 * native views), so nothing here knows about a screen.
 *
 * What others wrote never becomes HTML, and nothing it names is loaded by itself: a picture of the
 * web is a link, since fetching it would tell its owner who reads what. Only pictures of Files,
 * written `![name](file:<id>)`, are pictures.
 */
import { isAppAddress } from "./addresses";
import { noteLink } from "./notes";

export type Align = "start" | "center" | "end" | null;

export type Inline =
  | { kind: "text"; text: string }
  | { kind: "strong" | "em" | "strike"; content: Inline[] }
  | { kind: "code"; text: string }
  | { kind: "math"; text: string }
  | { kind: "link"; href: string; content: Inline[] }
  /** `[[Name|label]]` of a note (`notes`): another file of the same space. */
  | { kind: "note"; name: string; label: string }
  | { kind: "image"; file: string; alt: string }
  | { kind: "break" };

export interface ListItem {
  /** A box, ticked or not; undefined when the item has none. */
  checked?: boolean;
  blocks: Block[];
}

export type Block =
  | { kind: "heading"; level: number; content: Inline[] }
  | { kind: "paragraph"; content: Inline[] }
  | { kind: "list"; ordered: boolean; start: number; items: ListItem[] }
  | { kind: "quote"; blocks: Block[] }
  /** `closed` is false while the block is still being written. */
  | { kind: "code"; lang: string; text: string; closed: boolean }
  | { kind: "math"; text: string }
  | { kind: "table"; align: Align[]; head: Inline[][]; rows: Inline[][][] }
  | { kind: "rule" };

export interface MarkdownOptions {
  /** Nothing follows any more: a block left open ends with the text, instead of being waited for. */
  whole?: boolean;
  /**
   * A line break in a paragraph is one on screen (the default, as answers are written), or a space
   * (files whose lines were wrapped by hand).
   */
  breaks?: boolean;
  /** An answer of the assistant: `[Files](/files)` opens a screen of the app (ADR-0111). */
  app?: boolean;
  /** A Markdown file of Files: `[[Name]]` leads to another (ADR-0218). */
  notes?: boolean;
}

/** Lists and quotes inside each other, at most: past it, the rest is words. */
const MAX_DEPTH = 12;

const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*))?$/;
const FENCE = /^ {0,3}(`{3,}|~{3,})[ \t]*([^`]*)$/;
const QUOTE = /^ {0,3}>[ \t]?/;
const MARKER = /^([ \t]*)([-*+]|\d{1,9}[.)])(?:[ \t]+|$)/;
const DELIMITER = /^[ \t]*\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
const MATH_OPEN = /^ {0,3}(\$\$|\\\[)(.*)$/;

const blank = (line: string | undefined) => line === undefined || line.trim() === "";
const indentOf = (line: string) => line.length - line.trimStart().length;

export function parseMarkdown(source: string, options: MarkdownOptions = {}): Block[] {
  const lines = source.replace(/\r\n?/g, "\n").replace(/\t/g, "    ").split("\n");
  return blocksOf(lines, options, 0);
}

/** Whether a line starts something of its own, even right under a paragraph. */
function interrupts(lines: string[], i: number): boolean {
  const line = lines[i]!;
  if (RULE.test(line) || /^ {0,3}#{1,6}[ \t]/.test(line) || FENCE.test(line) || QUOTE.test(line)) return true;
  if (/^ {0,3}(\$\$|\\\[)/.test(line)) return true;
  const marker = MARKER.exec(line);
  // A sentence may go on with a number ("in\n1984. A year"): only a list from 1 interrupts it.
  if (marker && line.trim().length > marker[2]!.length)
    return !/^\d/.test(marker[2]!) || parseInt(marker[2]!, 10) === 1;
  return isTable(lines, i);
}

function isTable(lines: string[], i: number): boolean {
  const head = lines[i]!;
  const under = lines[i + 1];
  if (!head.includes("|") || under === undefined || !under.includes("-") || !DELIMITER.test(under))
    return false;
  return cells(head).length === cells(under).length;
}

function cells(line: string): string[] {
  const inner = line
    .trim()
    .replace(/^\|/, "")
    .replace(/(?<!\\)\|$/, "");
  // The unit of a formula (`{= milk * 1.2 | EUR}`) is no other cell.
  const whole = inner.replace(/\{=[^{}]*\}/g, (formula) => formula.replace(/(?<!\\)\|/g, "\\|"));
  return whole.split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"));
}

function blocksOf(lines: string[], options: MarkdownOptions, depth: number): Block[] {
  const blocks: Block[] = [];
  const words = (text: string) => parseInline(text, options);
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    if (blank(line)) {
      i++;
      continue;
    }

    const fence = FENCE.exec(line);
    if (fence) {
      const mark = fence[1]!;
      const margin = indentOf(line);
      const end = new RegExp(`^ {0,3}${mark[0] === "~" ? "~" : "`"}{${mark.length},}[ \\t]*$`);
      const body: string[] = [];
      i++;
      while (i < lines.length && !end.test(lines[i]!)) {
        const l = lines[i++]!;
        body.push(l.slice(Math.min(margin, indentOf(l))));
      }
      const closed = i < lines.length || options.whole === true;
      i++;
      const lang = fence[2]!.trim().split(/\s+/)[0] ?? "";
      blocks.push({ kind: "code", lang, text: body.join("\n"), closed });
      continue;
    }

    const math = MATH_OPEN.exec(line);
    if (math) {
      const end = math[1] === "$$" ? "$$" : "\\]";
      const body: string[] = [];
      let rest = math[2]!;
      for (;;) {
        const at = rest.indexOf(end);
        if (at >= 0) {
          body.push(rest.slice(0, at));
          break;
        }
        body.push(rest);
        if (++i >= lines.length) break;
        rest = lines[i]!;
      }
      i++;
      blocks.push({ kind: "math", text: body.join("\n").trim() });
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      const title = (heading[2] ?? "").replace(/(^|[ \t])#+[ \t]*$/, "").trim();
      blocks.push({ kind: "heading", level: heading[1]!.length, content: words(title) });
      i++;
      continue;
    }

    if (RULE.test(line)) {
      blocks.push({ kind: "rule" });
      i++;
      continue;
    }

    if (depth < MAX_DEPTH && QUOTE.test(line)) {
      const body: string[] = [];
      while (i < lines.length && QUOTE.test(lines[i]!)) body.push(lines[i++]!.replace(QUOTE, ""));
      blocks.push({ kind: "quote", blocks: blocksOf(body, options, depth + 1) });
      continue;
    }

    if (depth < MAX_DEPTH && MARKER.test(line)) {
      const [list, next] = listOf(lines, i, options, depth);
      blocks.push(list);
      i = next;
      continue;
    }

    if (isTable(lines, i)) {
      const head = cells(line);
      const align = cells(lines[i + 1]!).map((c): Align => {
        const [left, right] = [c.startsWith(":"), c.endsWith(":")];
        return left && right ? "center" : right ? "end" : left ? "start" : null;
      });
      i += 2;
      const rows: Inline[][][] = [];
      while (i < lines.length && !blank(lines[i]) && lines[i]!.includes("|")) {
        const row = cells(lines[i++]!);
        rows.push(head.map((_, c) => words(row[c] ?? "")));
      }
      blocks.push({ kind: "table", align, head: head.map(words), rows });
      continue;
    }

    const body = [line.trim()];
    i++;
    while (i < lines.length && !blank(lines[i]) && !interrupts(lines, i)) body.push(lines[i++]!.trim());
    blocks.push({ kind: "paragraph", content: words(body.join("\n")) });
  }
  return blocks;
}

/** The list that starts at line `from`, and the line after it. */
function listOf(
  lines: string[],
  from: number,
  options: MarkdownOptions,
  depth: number,
): [Extract<Block, { kind: "list" }>, number] {
  const first = MARKER.exec(lines[from]!)!;
  const base = first[1]!.length;
  const ordered = /^\d/.test(first[2]!);
  const items: ListItem[] = [];
  let i = from;
  /** A mark of this very list, not of one inside it nor of another kind. */
  const own = (line: string) => {
    const m = RULE.test(line) ? null : MARKER.exec(line);
    return m && m[1]!.length < base + 2 && /^\d/.test(m[2]!) === ordered ? m : null;
  };
  while (i < lines.length) {
    const mark = own(lines[i]!);
    if (!mark) break;
    const offset = Math.min(mark[0].length, mark[1]!.length + mark[2]!.length + 4);
    const body = [lines[i]!.slice(offset)];
    i++;
    while (i < lines.length) {
      const line = lines[i]!;
      if (blank(line)) {
        // A blank line ends the list, unless what follows is inside the item or is the next one.
        let next = i + 1;
        while (next < lines.length && blank(lines[next])) next++;
        if (next >= lines.length || indentOf(lines[next]!) < base + 2) {
          if (next < lines.length && own(lines[next]!)) i = next;
          break;
        }
        body.push("");
        i++;
        continue;
      }
      const indent = indentOf(line);
      if (indent >= base + 2) body.push(line.slice(Math.min(indent, offset)));
      else if (!MARKER.test(line) && !blank(body[body.length - 1]) && !interrupts(lines, i))
        body.push(line.trim());
      else break;
      i++;
    }
    const box = /^\[([ xX])\][ \t]+/.exec(body[0]!);
    if (box) body[0] = body[0]!.slice(box[0].length);
    items.push({
      ...(box && { checked: box[1] !== " " }),
      blocks: blocksOf(body, options, depth + 1),
    });
  }
  return [{ kind: "list", ordered, start: ordered ? parseInt(first[2]!, 10) : 1, items }, i];
}

const WORD = /[\p{L}\p{N}_]/u;
const FILE = /^file:([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i;

/** Only the web and mail: nothing that runs, reads this computer or hides where it goes. */
const safe = (href: string) => /^(https?:\/\/[^\s/]|mailto:[^\s@]+@)[^\s\p{Cc}]*$/iu.test(href);

/** The words of one block: emphasis, code, links, formulas. A mark without its other half is text. */
export function parseInline(source: string, options: MarkdownOptions = {}): Inline[] {
  const out: Inline[] = [];
  let plain = "";
  // Marks whose other half is nowhere further: looked for once, not at each of their openings.
  const alone = new Set<string>();
  const flush = () => {
    if (plain) out.push({ kind: "text", text: plain });
    plain = "";
  };
  const add = (token: Inline, length: number) => {
    flush();
    out.push(token);
    i += length;
  };
  const inside = (text: string) => parseInline(text, options);

  /** Where the second half of a mark is, from `from`; -1 when there is none. */
  const closing = (mark: string, from: number): number => {
    if (alone.has(mark)) return -1;
    const char = mark[0]!;
    for (let at = source.indexOf(mark, from); at >= 0; at = source.indexOf(mark, at + 1)) {
      const after = source[at + mark.length] ?? "";
      if (at === from || /\s/.test(source[at - 1]!) || source[at - 1] === "\\") continue;
      if (mark.length === 1 && (after === char || source[at - 1] === char)) continue;
      if (char === "_" && WORD.test(after)) continue;
      return at;
    }
    alone.add(mark);
    return -1;
  };

  let i = 0;
  while (i < source.length) {
    const c = source[i]!;
    const rest = () => source.slice(i);

    if (c === "\n") {
      if (options.breaks === false) {
        plain += " ";
        i++;
      } else add({ kind: "break" }, 1);
      continue;
    }

    if (c === "\\") {
      const next = source[i + 1] ?? "";
      if (next === "(") {
        const end = source.indexOf("\\)", i + 2);
        if (end > 0) {
          add({ kind: "math", text: source.slice(i + 2, end).trim() }, end + 2 - i);
          continue;
        }
      }
      if (/[!-/:-@[-`{-~]/.test(next)) {
        plain += next;
        i += 2;
        continue;
      }
    }

    // A formula of the answer (`{= price * people}`): its marks are arithmetic.
    if (c === "{" && source[i + 1] === "=") {
      const end = source.indexOf("}", i + 2);
      if (end > 0 && end - i < 600) {
        plain += source.slice(i, end + 1);
        i = end + 1;
        continue;
      }
    }

    if (c === "`") {
      const run = /^`+/.exec(rest())![0];
      if (!alone.has(run)) {
        let end = source.indexOf(run, i + run.length);
        while (end >= 0 && source[end + run.length] === "`") {
          while (source[end] === "`") end++;
          end = source.indexOf(run, end);
        }
        if (end >= 0) {
          const text = source.slice(i + run.length, end).replace(/\n/g, " ");
          const trimmed = /^ .*[^ ].* $/.test(text) ? text.slice(1, -1) : text;
          add({ kind: "code", text: trimmed }, end + run.length - i);
          continue;
        }
        alone.add(run);
      }
      plain += run;
      i += run.length;
      continue;
    }

    if (c === "$" && /\S/.test(source[i + 1] ?? "") && source[i + 1] !== "$") {
      // "$5 to $10" is money: a formula does not end on a space nor right before a digit.
      let end = source.indexOf("$", i + 1);
      while (end > 0 && source[end - 1] === "\\") end = source.indexOf("$", end + 1);
      if (end > 0 && !/\s/.test(source[end - 1]!) && !/\d/.test(source[end + 1] ?? "")) {
        const text = source.slice(i + 1, end);
        if (!text.includes("\n")) {
          add({ kind: "math", text }, end + 1 - i);
          continue;
        }
      }
    }

    if (options.notes && c === "[" && source[i + 1] === "[") {
      const end = source.indexOf("]]", i + 2);
      const inner = end < 0 ? "" : source.slice(i + 2, end);
      const note = /[[\n]/.test(inner) ? null : noteLink(inner);
      if (note) {
        add({ kind: "note", ...note }, end + 2 - i);
        continue;
      }
    }

    if (c === "[" || (c === "!" && source[i + 1] === "[")) {
      const link = linkAt(source, c === "!" ? i + 1 : i, alone);
      if (link) {
        const picture = c === "!";
        const length = link.end - i;
        const file = FILE.exec(link.href)?.[1]?.toLowerCase();
        if (picture && file) add({ kind: "image", file, alt: link.label }, length);
        else if (safe(link.href) || (options.app && isAppAddress(link.href))) {
          const content = inside(link.label);
          add(
            {
              kind: "link",
              href: link.href,
              content: content.length > 0 ? content : [{ kind: "text", text: link.href }],
            },
            length,
          );
        } else {
          // Nothing a click should open: its words stay.
          flush();
          out.push(...inside(link.label || link.href));
          i += length;
        }
        continue;
      }
    }

    if (c === "<") {
      const br = /^<br\s*\/?>/i.exec(rest().slice(0, 12));
      if (br) {
        add({ kind: "break" }, br[0].length);
        continue;
      }
      const auto = /^<((?:https?:\/\/|mailto:)[^\s<>]+)>/i.exec(rest());
      if (auto && safe(auto[1]!)) {
        add(
          {
            kind: "link",
            href: auto[1]!,
            content: [{ kind: "text", text: auto[1]!.replace(/^mailto:/i, "") }],
          },
          auto[0].length,
        );
        continue;
      }
    }

    if ((c === "h" || c === "H") && !WORD.test(source[i - 1] ?? "")) {
      const href = bareAddress(rest());
      if (href) {
        add({ kind: "link", href, content: [{ kind: "text", text: href }] }, href.length);
        continue;
      }
    }

    if (c === "*" || c === "_" || c === "~") {
      const run = new RegExp(`^\\${c}+`).exec(rest())![0].length;
      const opens =
        /\S/.test(source[i + run] ?? "") && (c !== "_" || !WORD.test(source[i - 1] ?? "")) && run <= 3;
      const size = c === "~" ? (run === 2 ? 2 : 0) : run;
      const end = opens && size > 0 ? closing(c.repeat(size), i + size) : -1;
      if (end > 0) {
        const content = inside(source.slice(i + size, end));
        const token: Inline =
          c === "~"
            ? { kind: "strike", content }
            : size === 1
              ? { kind: "em", content }
              : size === 2
                ? { kind: "strong", content }
                : { kind: "strong", content: [{ kind: "em", content }] };
        add(token, end + size - i);
        continue;
      }
      plain += c.repeat(run);
      i += run;
      continue;
    }

    plain += c;
    i++;
  }
  flush();
  return out;
}

/** `[label](address "title")` from its first bracket. */
function linkAt(
  source: string,
  from: number,
  alone: Set<string>,
): { label: string; href: string; end: number } | null {
  if (alone.has("](")) return null;
  if (source.indexOf("](", from) < 0) {
    alone.add("](");
    return null;
  }
  let depth = 0;
  let close = -1;
  for (let i = from; i < Math.min(source.length, from + 2000); i++) {
    if (source[i] === "\\") i++;
    else if (source[i] === "[") depth++;
    else if (source[i] === "]" && --depth === 0) {
      close = i;
      break;
    }
  }
  if (close < 0 || source[close + 1] !== "(") return null;
  let parens = 1;
  let i = close + 2;
  for (; i < source.length; i++) {
    if (/\s/.test(source[i]!)) break;
    if (source[i] === "(") parens++;
    else if (source[i] === ")" && --parens === 0) break;
  }
  const href = source.slice(close + 2, i).replace(/^<(.*)>$/, "$1");
  const tail = /^(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)/.exec(source.slice(i, i + 500));
  if (!tail || !href) return null;
  return { label: source.slice(from + 1, close), href, end: i + tail[0].length };
}

/** An address written as it is, without the punctuation of the sentence around it. */
function bareAddress(text: string): string | null {
  const found = /^https?:\/\/[^\s<>"`|]+/i.exec(text.slice(0, 2100))?.[0];
  if (!found) return null;
  let href = found;
  for (;;) {
    const last = href[href.length - 1]!;
    const unmatched = last === ")" && href.split(")").length > href.split("(").length;
    if (!unmatched && !/[.,;:!?'*_\]]/.test(last)) break;
    href = href.slice(0, -1);
  }
  return safe(href) ? href : null;
}

/** The words of some inline content, without its marks. */
export function inlineText(content: Inline[], links: "words" | "spoken" = "words"): string {
  return content
    .map((t): string => {
      switch (t.kind) {
        case "text":
        case "code":
        case "math":
          return t.text;
        case "image":
          return t.alt;
        case "break":
          return "\n";
        case "note":
          return t.label;
        case "link": {
          const words = inlineText(t.content, links);
          // An address alone is no word to hear.
          return links === "spoken" && /^(https?:\/\/|mailto:)/i.test(words) ? "" : words;
        }
        default:
          return inlineText(t.content, links);
      }
    })
    .join("");
}

/** A document as plain text: its words, a line per list item and per table row. */
export function plainText(source: string): string {
  const write = (blocks: Block[], gap: string): string =>
    blocks
      .map((b): string => {
        switch (b.kind) {
          case "heading":
          case "paragraph":
            return inlineText(b.content);
          case "quote":
            return write(b.blocks, "\n");
          case "code":
          case "math":
            return b.text;
          case "rule":
            return "";
          case "table":
            return rowsAsText(b, "words").join("\n");
          case "list":
            return b.items
              .map((item, n) => {
                const mark =
                  item.checked === undefined
                    ? b.ordered
                      ? `${b.start + n}.`
                      : "•"
                    : item.checked
                      ? "✓"
                      : "☐";
                return `${mark} ${write(item.blocks, "\n").replace(/\n/g, "\n  ")}`;
              })
              .join("\n");
        }
      })
      .filter(Boolean)
      .join(gap);
  return write(parseMarkdown(source), "\n\n");
}

/** Each row of a table as a sentence: the name of the column, then what it holds. */
function rowsAsText(table: Extract<Block, { kind: "table" }>, links: "words" | "spoken"): string[] {
  const names = table.head.map((h) => inlineText(h, links).trim());
  return table.rows.map((row) =>
    row
      .map((cell, c) => {
        const value = inlineText(cell, links).replace(/\n/g, " ").trim();
        return value && names[c] ? `${names[c]}: ${value}` : value;
      })
      .filter(Boolean)
      .join(", "),
  );
}

/** An answer as it should be heard: no marks, no addresses, and a word where code was. */
export function spokenText(
  source: string,
  codeOmitted: string,
  /** What a block of code says by itself, when it is more than code (`spokenCode` of `views`). */
  said: (block: Extract<Block, { kind: "code" }>) => string[] | null = () => null,
): string {
  const lines = (blocks: Block[]): string[] =>
    blocks.flatMap((b): string[] => {
      switch (b.kind) {
        case "heading":
        case "paragraph":
          return inlineText(b.content, "spoken").split("\n");
        case "quote":
          return lines(b.blocks);
        case "code":
          return said(b)?.flatMap((text) => lines(parseMarkdown(text))) ?? [codeOmitted];
        case "math":
          return [b.text];
        case "rule":
          return [];
        case "table":
          return rowsAsText(b, "spoken");
        case "list":
          return b.items.flatMap((item) => lines(item.blocks));
      }
    });
  return lines(parseMarkdown(source))
    .map((l) => l.replace(/\s+/g, " ").trim())
    .filter(Boolean)
    .join("\n");
}
