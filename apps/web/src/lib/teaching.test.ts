import { describe, expect, it } from "vitest";
import type { TeachingExample } from "./api";
import { asLines, dollars, isBusy, searched } from "./teaching";

const example = (question: string, answer: string, kept = true): TeachingExample => ({
  id: question,
  question,
  answer,
  kept,
  source: "model",
});

describe("teaching", () => {
  it("writes the kept examples one per line", () => {
    const lines = asLines("Be kind.", [example("A\nB", "C"), example("D", "E", false)]);
    expect(lines.split("\n")).toHaveLength(2);
    expect(JSON.parse(lines)).toEqual({
      messages: [
        { role: "system", content: "Be kind." },
        { role: "user", content: "A\nB" },
        { role: "assistant", content: "C" },
      ],
    });
  });

  it("finds an example by the words of its question or its answer", () => {
    const all = [example("Where is my order?", "On its way."), example("A refund?", "Within a week.")];
    expect(searched(all, "ORDER way")).toEqual([all[0]]);
    expect(searched(all, " ")).toHaveLength(2);
    expect(searched(all, "order week")).toEqual([]);
  });

  it("knows what goes on by itself, and what a price is", () => {
    expect(isBusy({ status: "sending" })).toBe(true);
    expect(isBusy({ status: "review" })).toBe(false);
    expect(dollars(5_200_000)).toBe(5.2);
  });
});
