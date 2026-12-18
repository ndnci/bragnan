import { describe, expect, it } from "vitest";
import { shownPresence, speechTopics } from "./speech";

describe("shownPresence", () => {
  it("says it has no model only at rest", () => {
    expect(shownPresence("idle", true)).toBe("unconfigured");
    expect(shownPresence("idle", false)).toBe("idle");
    expect(shownPresence("thinking", true)).toBe("thinking");
    expect(shownPresence("offline", true)).toBe("offline");
  });
});

describe("speechTopics", () => {
  it("puts the missing model first", () => {
    const topics = speechTopics({ unconfigured: true, waiting: 2, presence: "idle" });
    expect(topics.map((t) => t.kind)).toEqual(["noModel", "approvals"]);
  });

  it("is silent when there is nothing to say", () => {
    expect(speechTopics({ unconfigured: false, waiting: 0, presence: "idle" })).toEqual([]);
  });

  it("leaves approvals to the request that asks on screen", () => {
    expect(speechTopics({ unconfigured: false, waiting: 1, presence: "waitingConfirmation" })).toEqual([]);
  });

  it("changes the id of the approvals with their number, so a hidden message comes back", () => {
    const one = speechTopics({ unconfigured: false, waiting: 1, presence: "idle" })[0];
    const two = speechTopics({ unconfigured: false, waiting: 2, presence: "idle" })[0];
    expect(one?.id).not.toBe(two?.id);
  });
});
