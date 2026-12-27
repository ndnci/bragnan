import { beforeEach, expect, it, vi } from "vitest";
import { KEPT, keepNotes, keptNotes } from "./notesKept";

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => kept.set(k, v),
  });
});

it("keeps each version, wish and language apart, and forgets the oldest", () => {
  keepNotes("0.1.0", "summary", "fr", "Court");
  keepNotes("0.1.0", "summary", "fr", "Plus court");
  expect(keptNotes("0.1.0", "summary", "fr")).toBe("Plus court");
  expect(keptNotes("0.1.0", "translation", "fr")).toBeNull();
  expect(keptNotes("0.1.0", "summary", "de")).toBeNull();
  for (let i = 0; i < KEPT; i++) keepNotes(`0.2.${i}`, "summary", "fr", "x");
  expect(keptNotes("0.1.0", "summary", "fr")).toBeNull();
  expect(keptNotes("0.2.0", "summary", "fr")).toBe("x");
});

it("reads nothing from what it did not write", () => {
  localStorage.setItem("bragnan.updates.notes", '[{"of":1},null]');
  expect(keptNotes("0.1.0", "summary", "fr")).toBeNull();
  localStorage.setItem("bragnan.updates.notes", "{");
  expect(keptNotes("0.1.0", "summary", "fr")).toBeNull();
});
