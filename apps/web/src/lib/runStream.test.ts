import { describe, expect, it } from "vitest";
import { withCreated, withoutChoices } from "./runStream";

describe("an answer that asks how to go on", () => {
  const choices = ["In the shared space", "Forget it"];
  const asked = "Where are your tasks?";

  it("leaves out the list at its end, shown as buttons", () => {
    expect(withoutChoices(`${asked}\n\n1. In the shared space\n2. Forget it`, choices)).toBe(asked);
  });

  it("keeps everything else", () => {
    const own = `${asked}\n\n1. In the shared space\n2. Another one`;
    expect(withoutChoices(own, choices)).toBe(own);
    expect(withoutChoices(asked, [])).toBe(asked);
  });
});

describe("what a request created", () => {
  const cat = { id: "1", name: "cat.png", mime: "image/png" };
  const first = { model: "gpt-image-2", service: "OpenAI", files: [cat] };

  it("is shown once, even when a reconnection says it again", () => {
    const shown = withCreated([], { ...first, step_id: "s", use: "image" });
    expect(shown).toEqual([first]);
    expect(withCreated(shown, first)).toBe(shown);
  });

  it("adds the files not shown yet, and reads nothing from what it does not know", () => {
    const dog = { id: "2", name: "dog.png", mime: "image/png" };
    expect(withCreated([first], { ...first, files: [cat, dog] })).toEqual([
      first,
      { ...first, files: [dog] },
    ]);
    expect(withCreated([first], { files: "none" })).toEqual([first]);
  });
});
