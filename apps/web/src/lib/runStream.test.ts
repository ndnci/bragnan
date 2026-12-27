import { describe, expect, it } from "vitest";
import { isWaiting, NOTHING_YET, withCreated, withoutChoices, withWritten, type RunView } from "./runStream";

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

describe("the answer being written", () => {
  const running: RunView = { ...NOTHING_YET, phase: "running", text: "Half " };

  it("grows piece by piece, or is given whole", () => {
    expect(withWritten({ ...running, phase: "queued" }, "of it", false)).toMatchObject({
      phase: "running",
      writing: true,
      text: "Half of it",
    });
    expect(withWritten(running, "All", true).text).toBe("All");
  });

  it("does not take a request that waits for one that writes, when its text comes after", () => {
    const stopped = { reason: "max_steps", choices: [], limit: true } as const;
    const paused: RunView = { ...running, phase: "paused", stopped: { ...stopped, choices: [] } };
    for (const whole of [true, false])
      expect(withWritten(paused, "of it", whole)).toMatchObject({
        phase: "paused",
        writing: false,
        stopped: { limit: true },
      });
    expect(withWritten({ ...running, phase: "waiting_user" }, "So far", true)).toMatchObject({
      phase: "waiting_user",
      text: "So far",
    });
    expect(isWaiting(running)).toBe(false);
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
