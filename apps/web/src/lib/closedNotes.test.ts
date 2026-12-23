import { beforeEach, describe, expect, it, vi } from "vitest";

const kept = new Map<string, string>();
const storage = {
  getItem: (k: string) => kept.get(k) ?? null,
  setItem: (k: string, v: string) => void kept.set(k, v),
};

/** The page, opened again. */
const page = async () => {
  vi.resetModules();
  return await import("./closedNotes");
};

describe("a note closed beside an answer", () => {
  beforeEach(() => {
    kept.clear();
    vi.stubGlobal("localStorage", storage);
  });

  it("stays closed when the page is read again, and closes no other", async () => {
    const { useClosedNotes } = await page();
    useClosedNotes.getState().close("run-topic");
    expect(useClosedNotes.getState().closed).toEqual(["run-topic"]);
    const again = (await page()).useClosedNotes;
    expect(again.getState().closed).toEqual(["run-topic"]);
  });

  it("forgets the oldest ones", async () => {
    const { KEPT, useClosedNotes } = await page();
    for (let i = 0; i <= KEPT; i++) useClosedNotes.getState().close(`run-${i}`);
    const { closed } = useClosedNotes.getState();
    expect(closed).toHaveLength(KEPT);
    expect(closed).not.toContain("run-0");
    expect(closed).toContain(`run-${KEPT}`);
  });

  it("lasts as long as the page where nothing can be kept, or what was kept is damaged", async () => {
    kept.set("bragnan.notes.closed", "{oops");
    vi.stubGlobal("localStorage", {
      ...storage,
      setItem: () => {
        throw new Error("full");
      },
    });
    const { useClosedNotes } = await page();
    useClosedNotes.getState().close("run-topic");
    expect(useClosedNotes.getState().closed).toEqual(["run-topic"]);
  });
});
