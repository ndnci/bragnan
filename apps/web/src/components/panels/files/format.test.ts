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
});

describe("previewKind", () => {
  it("previews safe media and never SVG or HTML", () => {
    expect(previewKind("image/png")).toBe("image");
    expect(previewKind("image/svg+xml")).toBeNull();
    expect(previewKind("text/html")).toBeNull();
    expect(previewKind("application/pdf")).toBe("pdf");
    expect(previewKind("text/plain")).toBe("text");
    expect(previewKind("video/mp4")).toBe("video");
    expect(previewKind("model/stl", "part.stl")).toBe("scene");
    expect(previewKind("application/json", "Run.scene.json")).toBe("scene");
    expect(previewKind("application/json", "scene.json")).toBe("text");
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
