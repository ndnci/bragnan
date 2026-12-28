import { readFileSync } from "node:fs";
import { join } from "node:path";
import { MAX_EDIT_BYTES } from "@bragnan/client/edit";
import { MAX_TOGETHER_BYTES } from "@bragnan/client/together";
import { describe, expect, it } from "vitest";
import { folderPaths, formatBytes, previewKind } from "./format";

describe("formatBytes", () => {
  it("uses binary units with one decimal below ten", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1023)).toBe("1023 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(18 * 1024)).toBe("18 KB");
    expect(formatBytes(1.2 * 1024 * 1024)).toBe("1.2 MB");
    expect(formatBytes(10 * 1024 ** 3)).toBe("10 GB");
  });

  it("writes the number and the unit as the language does", () => {
    const plain = (s: string) => s.replace(/\s/g, " ");
    expect(plain(formatBytes(1.5 * 1024 ** 2, "fr"))).toBe("1,5 Mo");
    expect(plain(formatBytes(3 * 1024 ** 3, "fr"))).toBe("3 Go");
    expect(plain(formatBytes(18 * 1024, "de"))).toBe("18 kB");
  });
});

describe("previewKind", () => {
  it("shows safe media, and SVG or HTML as text only", () => {
    expect(previewKind("image/png")).toBe("image");
    expect(previewKind("image/svg+xml")).toBe("text");
    expect(previewKind("text/html")).toBe("text");
    expect(previewKind("application/pdf")).toBe("pdf");
    expect(previewKind("application/vnd.openxmlformats-officedocument.wordprocessingml.document")).toBe(
      "office",
    );
    expect(previewKind("application/vnd.ms-excel")).toBeNull();
    expect(previewKind("text/plain")).toBe("text");
    expect(previewKind("video/mp4")).toBe("video");
    expect(previewKind("model/stl", "part.stl")).toBe("scene");
    expect(previewKind("application/json", "Run.scene.json")).toBe("scene");
    expect(previewKind("application/json", "scene.json")).toBe("text");
  });
});

describe("a file edited here", () => {
  it("has the limit of the server", () => {
    const server = readFileSync(join(__dirname, "../../../../../../crates/files/src/lib.rs"), "utf8");
    const written = /MAX_EDIT_BYTES: i64 = ([\d* ]+);/.exec(server)?.[1] ?? "";
    expect(written.split("*").reduce((n, part) => n * Number(part), 1)).toBe(MAX_EDIT_BYTES);
  });

  it("is written together up to the limit of the server", () => {
    const server = readFileSync(join(__dirname, "../../../../../../crates/files/src/together.rs"), "utf8");
    const written = /MAX_FILE: i64 = ([\d* ]+);/.exec(server)?.[1] ?? "";
    expect(written.split("*").reduce((n, part) => n * Number(part), 1)).toBe(MAX_TOGETHER_BYTES);
  });
});

describe("folderPaths", () => {
  it("names folders by their full path, sorted", () => {
    expect(
      folderPaths([
        { id: "b", name: "Inner", parent_id: "a" },
        { id: "a", name: "Docs", parent_id: null },
        { id: "c", name: "Archive" },
      ]),
    ).toEqual([
      { value: "c", label: "Archive" },
      { value: "a", label: "Docs" },
      { value: "b", label: "Docs / Inner" },
    ]);
  });
});
