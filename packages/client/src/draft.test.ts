import { describe, expect, it } from "vitest";
import {
  LONG_PASTE,
  MAX_ATTACHMENTS,
  MAX_CHARACTERS,
  addFiles,
  addText,
  asQuote,
  characters,
  emptyDraft,
  excess,
  insertAt,
  pastedBetween,
  pasteOf,
  removeItem,
  sameFiles,
  sentDraft,
  uploadName,
  viewOf,
  withReferences,
} from "./draft";

const image = (name = "image.png", modified = 1, body = "x") =>
  new File([body], name, { type: "image/png", lastModified: modified });
const doc = (name: string, modified = 1) =>
  new File(["abc"], name, { type: "application/pdf", lastModified: modified });
const imageLabel = (n: number) => `Pasted image ${n}`;
const textFile = (name: string, text: string) => new File([text], name, { type: "text/plain" });
const textLabel = (n: number) => `Pasted text ${n}`;

describe("what a paste becomes", () => {
  it("leaves ordinary text to the browser, up to the limit", () => {
    expect(pasteOf({ files: [], text: "hello", html: false })).toBeNull();
    expect(pasteOf({ files: [], text: "a".repeat(LONG_PASTE), html: true })).toBeNull();
    expect(pasteOf({ files: [], text: "", html: false })).toBeNull();
  });

  it("keeps a longer text aside, with Unix line ends", () => {
    const text = "a\r\n".repeat(LONG_PASTE);
    expect(pasteOf({ files: [], text, html: false })).toEqual({
      kind: "text",
      text: "a\n".repeat(LONG_PASTE),
    });
    // Emoji count once, as on the server.
    expect(pasteOf({ files: [], text: "😀".repeat(LONG_PASTE), html: false })).toBeNull();
  });

  it("takes files, but the text when a program adds a picture of it", () => {
    const files = [image()];
    // A picture copied from a page has HTML and no text.
    expect(pasteOf({ files, text: "", html: true })).toEqual({ kind: "files", files });
    // A file manager gives the file and its path.
    expect(pasteOf({ files, text: "/home/ada/image.png", html: false })).toEqual({ kind: "files", files });
    // Cells copied from a spreadsheet.
    expect(pasteOf({ files, text: "1\t2", html: true })).toBeNull();
  });
});

describe("a long text that comes at once in a field", () => {
  const long = "é".repeat(LONG_PASTE + 1);
  it("is told apart from what was there, wherever it came", () => {
    expect(pastedBetween("Read this: ", `Read this: ${long}`)).toEqual({ text: long, rest: "Read this: " });
    expect(pastedBetween("ab", `a${long}b`)).toEqual({ text: long, rest: "ab" });
    expect(pastedBetween("", long)).toEqual({ text: long, rest: "" });
  });
  it("is not what a person types, nor a short paste", () => {
    expect(pastedBetween("hell", "hello")).toBeNull();
    expect(pastedBetween("", "x".repeat(LONG_PASTE))).toBeNull();
    expect(pastedBetween(long, "")).toBeNull();
  });
});

describe("the files of a draft", () => {
  it("numbers pictures from the clipboard, which are all called image.png", () => {
    let draft = addFiles(emptyDraft, [image()], imageLabel);
    draft = addFiles(draft, [image()], imageLabel);
    expect(draft.items.map((i) => i.label)).toEqual(["Pasted image 1", "Pasted image 2"]);
    // Numbers go on after a removal: nobody reads "image 2" for two different pictures.
    draft = addFiles(removeItem(draft, draft.items[1]!.key), [image()], imageLabel);
    expect(draft.items.map((i) => i.label)).toEqual(["Pasted image 1", "Pasted image 3"]);
    expect(new Set(draft.items.map((i) => i.key)).size).toBe(2);
  });

  it("keeps the same file once, and different files with the same name", () => {
    let draft = addFiles(emptyDraft, [doc("scan.pdf", 1), doc("scan.pdf", 1)], imageLabel);
    expect(draft.items).toHaveLength(1);
    draft = addFiles(draft, [doc("scan.pdf", 2)], imageLabel);
    expect(draft.items).toHaveLength(2);
    expect(draft.items[0]!.label).toBe("scan.pdf");
    // A file chosen on the disk keeps its name, even that one.
    expect(addFiles(emptyDraft, [image()], null).items[0]).toMatchObject({
      label: "image.png",
      pasted: false,
    });
  });

  it("numbers long texts and gives them back whole", async () => {
    let draft = addText(emptyDraft, "first", textLabel, textFile);
    draft = addText(removeItem(draft, 0), "second", textLabel, textFile);
    expect(draft.items.map((i) => [i.label, i.text])).toEqual([["Pasted text 2", "second"]]);
    expect(draft.items[0]!.file.name).toBe("Pasted text 2.txt");
    expect(await draft.items[0]!.file.text()).toBe("second");
  });

  it("uploads pasted things under a name of their own", () => {
    const now = new Date(2026, 11, 7, 9, 5);
    const draft = addText(
      addFiles(emptyDraft, [image(), doc("scan.pdf")], imageLabel),
      "words",
      textLabel,
      textFile,
    );
    expect(draft.items.map((i) => uploadName(i, now))).toEqual([
      "Pasted image 1 - 2026-12-07 09.05.png",
      "scan.pdf",
      "Pasted text 1 - 2026-12-07 09.05.txt",
    ]);
  });
});

describe("the message", () => {
  const see = (label: string) => `See attachment “${label}”.`;

  it("refers to the texts kept aside, not to other files", () => {
    const draft = addText(addFiles(emptyDraft, [doc("scan.pdf")], imageLabel), "words", textLabel, textFile);
    expect(withReferences(" Sum this up ", draft.items, see)).toBe(
      "Sum this up\n\nSee attachment “Pasted text 1”.",
    );
    expect(withReferences("", draft.items, see)).toBe("See attachment “Pasted text 1”.");
    expect(withReferences("", draft.items.slice(0, 1), see)).toBe("");
  });

  it("is checked against the server's limits", () => {
    expect(excess("a".repeat(MAX_CHARACTERS), [])).toEqual({ characters: 0, files: 0 });
    expect(excess("😀".repeat(MAX_CHARACTERS), [])).toEqual({ characters: 0, files: 0 });
    expect(excess("a".repeat(MAX_CHARACTERS + 3), []).characters).toBe(3);
    const many = Array.from({ length: MAX_ATTACHMENTS + 2 }, () => image());
    expect(excess("", addFiles(emptyDraft, many, imageLabel).items).files).toBe(2);
  });

  it("counts characters as the server does", () => {
    expect(characters("aé😀")).toBe(3);
    expect(characters("\ud83d")).toBe(1);
  });

  it("takes back the files of a message, and tells whether they are still the same", () => {
    const sent = [
      { id: "1", name: "a.png", mime: "image/png", size: 3 },
      { id: "2", name: "b.pdf", mime: "application/pdf", size: 4 },
    ];
    const draft = sentDraft(sent, (f) => new File([], f.name, { type: f.mime }));
    expect(draft.items.map((i) => [i.label, i.sent])).toEqual([
      ["a.png", "1"],
      ["b.pdf", "2"],
    ]);
    expect(sameFiles(draft.items, sent)).toBe(true);
    expect(sameFiles(removeItem(draft, 0).items, sent)).toBe(false);
    const more = addFiles(draft, [doc("scan.pdf")], imageLabel);
    expect(sameFiles(more.items, sent)).toBe(false);
    expect(sameFiles(removeItem(more, more.items[2]!.key).items, sent)).toBe(true);
  });

  it("takes a text back where the cursor is, over the selection", () => {
    expect(insertAt("ab", "X", 1, 1)).toEqual({ text: "aXb", cursor: 2 });
    expect(insertAt("hello world", "X", 0, 5)).toEqual({ text: "X world", cursor: 1 });
    expect(insertAt("ab", "X", 99, 99)).toEqual({ text: "abX", cursor: 3 });
  });
});

it("shows words of somewhere else as such, then leaves the place to ask", () => {
  expect(asQuote(" a \n\nb\n")).toBe("> a\n>\n> b\n\n");
});

describe("what can be shown", () => {
  it("goes by the type, then by the extension for text", () => {
    expect(viewOf({ name: "a.png", type: "image/png" })).toBe("image");
    expect(viewOf({ name: "a.heic", type: "image/heic" })).toBeNull();
    expect(viewOf({ name: "a.pdf", type: "application/pdf" })).toBe("pdf");
    expect(viewOf({ name: "notes.md", type: "" })).toBe("text");
    expect(viewOf({ name: "data.json", type: "application/json" })).toBe("text");
    expect(viewOf({ name: "a.docx", type: "application/vnd.openxmlformats" })).toBeNull();
  });
});
