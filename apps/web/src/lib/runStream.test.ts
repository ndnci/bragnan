import { describe, expect, it } from "vitest";
import { withoutChoices } from "./runStream";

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
