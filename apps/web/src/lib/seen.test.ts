import { beforeEach, describe, expect, it, vi } from "vitest";
import { subjectOf } from "./seen";
import { openSubject, useUi } from "./store";

const ID = "0198c0de-0000-7000-8000-000000000001";

describe("what a place shows", () => {
  beforeEach(() => vi.stubGlobal("window", undefined));

  it("is what a notification about it would name", () => {
    // Each of these is opened from a notification: the place it leads to says the same.
    for (const kind of [
      "run",
      "task",
      "person",
      "automation",
      "file",
      "app",
      "app_draft",
      "skill",
      "catalog_skill",
      "training",
      "teaching",
      "robot",
      "home",
    ]) {
      expect(openSubject({ kind, id: ID }), kind).toBe(true);
      expect(subjectOf(useUi.getState().route), kind).toEqual({ kind, id: ID });
    }
    openSubject({ kind: "settings", id: "updates" });
    expect(subjectOf(useUi.getState().route)).toEqual({ kind: "settings", id: "updates" });
    openSubject({ kind: "health" });
    expect(subjectOf(useUi.getState().route)).toEqual({ kind: "health" });
  });

  it("is nothing on a list", () => {
    for (const panel of ["tasks", "files", "automations", "apps", "skills", "memory", "home"] as const) {
      useUi.getState().openPanel(panel);
      expect(subjectOf(useUi.getState().route), panel).toBeNull();
    }
  });
});
