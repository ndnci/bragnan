import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  editKind,
  indent,
  indentUnit,
  isEditable,
  MAX_EDIT_BYTES,
  newLine,
  openText,
  outdent,
  place,
  savedText,
  type Change,
} from "./edit";
import { highlight } from "./highlight";

const bytes = (s: string) => new TextEncoder().encode(s);

/** The text after a change, its selection between brackets. */
const after = (text: string, c: Change | null) => {
  if (!c) return null;
  const now = text.slice(0, c.from) + c.insert + text.slice(c.to);
  return `${now.slice(0, c.select[0])}[${now.slice(...c.select)}]${now.slice(c.select[1])}`;
};

describe("a file opened and saved", () => {
  it("is the same, byte for byte, when nothing was typed", () => {
    for (const text of ["", "a\nb\n", "a\r\nb\r\n", "\uFEFFa\r\n", "é 😀\n\n"]) {
      const opened = openText(bytes(text));
      expect(opened?.text).not.toContain("\r");
      expect(savedText(opened!)).toBe(text);
    }
  });

  it("is refused when it is not UTF-8", () => {
    expect(openText(new Uint8Array([0x63, 0xe9, 0x21]))).toBeNull();
  });

  it("has the limit of the server", () => {
    const server = readFileSync(join(__dirname, "../../../crates/files/src/lib.rs"), "utf8");
    const written = /MAX_EDIT_BYTES: i64 = ([\d* ]+);/.exec(server)?.[1] ?? "";
    expect(written.split("*").reduce((n, part) => n * Number(part), 1)).toBe(MAX_EDIT_BYTES);
  });
});

describe("how a file is edited", () => {
  it.each([
    ["notes.txt", "text/plain", "text", ""],
    ["README", "text/plain", "text", ""],
    ["go", "text/plain", "text", ""],
    ["README.md", "text/markdown", "markdown", ""],
    [".env", "text/plain", "code", "ini"],
    [".env.local", "text/plain", "code", "ini"],
    ["compose.yml", "text/plain", "code", "yaml"],
    ["Makefile", "text/plain", "code", "makefile"],
    ["Dockerfile", "text/plain", "code", ""],
    ["main.rs", "text/plain", "code", "rust"],
    ["rows.csv", "text/csv", "code", ""],
    ["page", "text/html", "code", "xml"],
  ])("%s", (name, mime, kind, lang) => {
    expect(isEditable(mime)).toBe(true);
    expect(editKind(name, mime)).toEqual({ kind, lang });
  });

  it("never offers to edit a picture, a film or a document", () => {
    for (const mime of ["image/png", "video/mp4", "audio/mpeg", "application/pdf", "application/zip"])
      expect(isEditable(mime), mime).toBe(false);
  });

  it("knows the colours of every language it names", () => {
    const source = readFileSync(join(__dirname, "edit.ts"), "utf8");
    const table = source.slice(source.indexOf("const LANGUAGES"), source.indexOf("const PLAIN_CODE"));
    const langs = new Set([...table.matchAll(/: "([a-z]+)"/g)].map((m) => m[1] ?? ""));
    expect(langs.size).toBeGreaterThan(20);
    for (const lang of langs) expect(highlight("x = 1", lang), lang).not.toBeNull();
  });
});

describe("the keys", () => {
  it("Tab moves the lines of a selection, or writes a step", () => {
    expect(after("ab", indent("ab", 1, 1, "  "))).toBe("a  []b");
    expect(after("a\nb\nc", indent("a\nb\nc", 0, 4, "  "))).toBe("[  a\n  b\n]c");
    expect(after("a\n\nb", indent("a\n\nb", 1, 4, "\t"))).toBe("\ta[\n\n\tb]");
  });

  it("Shift+Tab takes one step away, where there is one", () => {
    expect(after("  a\n    b", outdent("  a\n    b", 3, 9, "  "))).toBe("a[\n  b]");
    expect(after("\tx", outdent("\tx", 2, 2, "\t"))).toBe("x[]");
    expect(outdent("x", 1, 1, "  ")).toBeNull();
  });

  it("Enter keeps the indentation", () => {
    expect(after("  a", newLine("  a", 3, 3))).toBe("  a\n  []");
    expect(after("\n", newLine("\n", 0, 0))).toBe("\n[]\n");
  });

  it("the step is the one of the file", () => {
    expect(indentUnit("a:\n  b: 1\n")).toBe("  ");
    expect(indentUnit("def f():\n    return 1\n")).toBe("    ");
    expect(indentUnit("all:\n\techo\n")).toBe("\t");
    expect(indentUnit("")).toBe("  ");
  });

  it("the place is counted from 1", () => {
    expect(place("ab\ncd", 0)).toEqual({ line: 1, column: 1 });
    expect(place("ab\ncd", 2)).toEqual({ line: 1, column: 3 });
    expect(place("ab\ncd", 3)).toEqual({ line: 2, column: 1 });
  });
});
