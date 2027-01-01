import { describe, expect, it } from "vitest";
import {
  NO_WORK,
  plain,
  withAloud,
  withPhase,
  withStep,
  withThought,
  withYours,
  workedSeconds,
} from "./work";

const at = (seconds: number) => new Date(1_800_000_000_000 + seconds * 1000).toISOString();

describe("what a request did on the way to its answer", () => {
  it("keeps what it thought, said and did in their order", () => {
    let work = withThought(withThought(NO_WORK, "The sky "), "first.");
    expect(work.lines).toEqual([{ kind: "thought", text: "The sky first.", live: true }]);
    work = withAloud(work, { kind: "thought", text: "The sky first." });
    work = withAloud(work, { kind: "said", text: "I look at the weather. " });
    work = withStep(withStep(work, "s1"), "s1");
    work = withThought(work, "Rain.");
    expect(work.lines).toEqual([
      { kind: "thought", text: "The sky first." },
      { kind: "said", text: "I look at the weather." },
      { kind: "step", id: "s1" },
      { kind: "thought", text: "Rain.", live: true },
    ]);
  });

  it("adds nothing for words that were taken back, and says when a text was cut", () => {
    expect(withAloud(NO_WORK, { kind: "said", text: "" })).toBe(NO_WORK);
    expect(withAloud(NO_WORK, { kind: "thought", text: "Long", cut: true }).lines).toEqual([
      { kind: "thought", text: "Long…" },
    ]);
  });

  it("keeps what the person wrote meanwhile in its place, in their words", () => {
    const work = withStep(withYours(withStep(NO_WORK, "s1"), " Not **Sam**, Alex\n"), "s2");
    expect(work.lines).toEqual([
      { kind: "step", id: "s1" },
      { kind: "yours", text: "Not **Sam**, Alex" },
      { kind: "step", id: "s2" },
    ]);
    expect(withYours(NO_WORK, " ")).toBe(NO_WORK);
  });

  it("counts the time it works, not the time it waits", () => {
    let work = withPhase(NO_WORK, "queued", at(0));
    work = withPhase(withPhase(work, "running", at(5)), "running", at(8));
    expect(workedSeconds(work, Date.parse(at(15)))).toBe(10);
    work = withPhase(work, "waiting_user", at(25));
    expect(workedSeconds(work, Date.parse(at(500)))).toBe(20);
    work = withPhase(withPhase(work, "running", at(600)), "succeeded", at(614));
    expect(workedSeconds(work, Date.parse(at(9000)))).toBe(34);
  });

  it("does not count the time between its end and when it was taken up again", () => {
    // Read from its start: that it was stopped is only said by what took it up again.
    let work = withPhase(withPhase(NO_WORK, "queued", at(0)), "running", at(5));
    work = withPhase(work, "queued", at(40_000), at(65));
    expect(workedSeconds(work, Date.parse(at(40_010)))).toBe(60);
    work = withPhase(work, "running", at(40_020));
    expect(workedSeconds(work, Date.parse(at(40_050)))).toBe(90);
    // Followed all along: its end was heard, and counts once.
    let followed = withPhase(withPhase(NO_WORK, "running", at(5)), "cancelled", at(65));
    followed = withPhase(withPhase(followed, "queued", at(40_000), at(65)), "running", at(40_020));
    expect(workedSeconds(followed, Date.parse(at(40_050)))).toBe(90);
  });

  it("thinks no more once it is over", () => {
    const over = withPhase(withThought(NO_WORK, "Rain"), "cancelled", at(1));
    expect(over.lines).toEqual([{ kind: "thought", text: "Rain" }]);
  });

  it("shows a thought without its marks", () => {
    expect(plain("## **Weighing** the `days`")).toBe("Weighing the days");
  });
});
