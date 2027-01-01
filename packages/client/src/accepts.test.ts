import { expect, it } from "vitest";
import { accepts } from "./accepts";

it("takes a file by the end of its name, its type or its family", () => {
  expect(accepts(".csv,.xlsx", "application/octet-stream", "Expenses.CSV")).toBe(true);
  expect(accepts("image/*", "image/webp", "beach")).toBe(true);
  expect(accepts("application/json", "application/json; charset=utf-8", "memories")).toBe(true);
  expect(accepts(".tar.gz", "application/gzip", "copy.tar.gz")).toBe(true);
});

it("leaves the others, and takes everything when nothing is asked", () => {
  expect(accepts("image/*", "application/pdf", "image.pdf")).toBe(false);
  expect(accepts(".md", "text/plain", "notes.md.txt")).toBe(false);
  expect(accepts(undefined, "application/pdf", "a.pdf")).toBe(true);
  expect(accepts(" , ", "application/pdf", "a.pdf")).toBe(true);
});
