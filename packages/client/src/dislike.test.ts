import { describe, expect, it } from "vitest";
import { dislikeMessage } from "./dislike";

const say = { reason: (d: string) => `Reason ${d}.`, again: "Answer again." };

describe("what somebody does not like", () => {
  it("says the reasons in their order, then their words, then what is wanted", () => {
    expect(dislikeMessage(new Set(["long", "asked"]), "  No ham. ", say)).toBe(
      "Reason asked. Reason long.\n\nNo ham.\n\nAnswer again.",
    );
    expect(dislikeMessage(new Set(), "", say)).toBe("Answer again.");
    expect(dislikeMessage(new Set(["wrong"]), "", { ...say, about: "About the menu:" })).toBe(
      "About the menu: Reason wrong.\n\nAnswer again.",
    );
  });
});
