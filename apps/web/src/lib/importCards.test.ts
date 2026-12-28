import { describe, expect, it } from "vitest";
import type { AgentImport, AgentImportPreview, AgentImportReport } from "./api";
import { cardsOfPreview, cardsOfReport, importFolders, progressOf } from "./importCards";

const nothing: AgentImportPreview = {
  platform: "hermes",
  instructions: [],
  memory: [],
  skills: [],
  conversations: [],
  automations: [],
  programs: [],
  projects: [],
  secrets: [],
  logins: [],
  files: [],
  files_total: 0,
  files_bytes: 0,
  not_imported: [],
  digest: {
    documents: { pieces: 0, tokens_in: 0, tokens_out: 0 },
    files: { pieces: 0, tokens_in: 0, tokens_out: 0 },
    conversations: [],
  },
};
const aside = { copies: 0, undone: 0, internal: 0, masked: 0, missing: 0 };

describe("the cards of an import", () => {
  it("shows no card for what the archive does not hold", () => {
    expect(cardsOfPreview(nothing)).toEqual([]);
  });

  it("counts the conversations of a person, and what was done beside them apart", () => {
    const conversations = {
      path: "state.db",
      conversations: 12,
      branches: 2,
      helpers: 5,
      automations: 30,
      messages: 900,
      records: 60,
      aside,
    };
    const cards = cardsOfPreview({ ...nothing, conversations: [conversations] });
    expect(cards).toEqual([{ place: "conversations", count: 14, more: { messages: 900, background: 35 } }]);
  });

  it("counts the scripts it ran without a model with its automations", () => {
    const programs = [{ name: "Stock watch", command: "stock.py", rhythm: "*/30 * * * *", was_on: true }];
    const cards = cardsOfPreview({ ...nothing, programs });
    expect(cards.map((c) => [c.place, c.count])).toEqual([["automations", 1]]);
  });

  it("keeps an empty project in sight", () => {
    const cards = cardsOfPreview({ ...nothing, projects: [{ name: "Garden", tasks: 0 }] });
    expect(cards.map((c) => [c.place, c.count, c.more.projects])).toEqual([["tasks", 0, 1]]);
  });

  it("does not guess how many people there are before anything is read", () => {
    const documents = { pieces: 1, tokens_in: 10, tokens_out: 1 };
    const cards = cardsOfPreview({ ...nothing, digest: { ...nothing.digest, documents } });
    expect(cards.map((c) => [c.place, c.count])).toEqual([["people", null]]);
  });

  it("marks what is missing, even when nothing of it is there", () => {
    const report = {
      instructions: 0,
      memory_documents: 0,
      documents: 0,
      documents_known: 0,
      skills: [],
      conversations: 3,
      conversation_duplicates: 1,
      background: 0,
      messages: 40,
      automations: 0,
      automations_known: 0,
      projects: 0,
      tasks: 0,
      tasks_known: 0,
      secrets: [],
      files_copied: 0,
      files_bytes: 0,
      logins: [],
      not_imported: [],
      check: {
        whole: false,
        lines: [
          { what: "conversations", expected: 4, there: 4 },
          { what: "files", expected: 2, there: 0 },
        ],
      },
    } as unknown as AgentImportReport;
    const cards = cardsOfReport({ report, digest: { status: "none" } } as AgentImport);
    expect(cards.map((c) => [c.place, c.count, c.short ?? false])).toEqual([
      ["conversations", 4, false],
      ["files", 0, true],
    ]);
  });
});

describe("the folders an import can go in", () => {
  it("names each by its path, and leaves the usual one to be offered apart", () => {
    const folders = [
      { id: "1", name: "Imports" },
      { id: "2", name: "Hermes", parent_id: "1" },
      { id: "3", name: "Archives" },
    ];
    expect(importFolders(folders)).toEqual([
      { value: "3", label: "Archives" },
      { value: "2", label: "Imports / Hermes" },
    ]);
  });
});

describe("how far an import is", () => {
  const step = (state: string, done: number, total: number) => ({ id: "files", state, done, total });

  it("weighs each step by what it has to do", () => {
    expect(progressOf([])).toBe(0);
    expect(progressOf([step("done", 0, 0), step("running", 49, 98), step("waiting", 0, 1)])).toBe(0.5);
    expect(progressOf([step("done", 3, 3), step("done", 0, 0)])).toBe(1);
  });

  it("never passes the end of a step that found more than was counted", () => {
    expect(progressOf([step("running", 12, 10), step("waiting", 0, 10)])).toBe(0.5);
  });
});
