import { describe, expect, it } from "vitest";
import { LAYOUTS, PHONES, suggestedLayouts } from "./layouts";

const ids = (text: string, of = LAYOUTS) => suggestedLayouts(text, of).suggested.map((s) => s.layout.id);

describe("what the assistant suggests", () => {
  it("is read line by line, the best first and each one once", () => {
    const { suggested, rest } = suggestedLayouts(
      "- workbench-flow: All on one page.\n- `classic`: Like a messenger: a thread.\n- classic: Again.",
      LAYOUTS,
    );
    expect(suggested.map((s) => [s.layout.id, s.why])).toEqual([
      ["workbench-flow", "All on one page."],
      ["classic", "Like a messenger: a thread."],
    ]);
    expect(rest).toBe("");
  });

  it("waits for the end of a line that is being written", () => {
    expect(suggestedLayouts("- presence-th", LAYOUTS)).toEqual({ suggested: [], rest: "" });
    expect(ids("- presence-thread: The sphere")).toEqual(["presence-thread"]);
  });

  it("is only what this screen has", () => {
    expect(ids("- workbench: Side by side.\n- focus: One answer.", PHONES)).toEqual(["focus"]);
    const { suggested, rest } = suggestedLayouts("None of them has a calendar.", LAYOUTS);
    expect([suggested, rest]).toEqual([[], "None of them has a calendar."]);
  });
});
