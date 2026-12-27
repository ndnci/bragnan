import { describe, expect, it } from "vitest";
import { insteadOf } from "./deleteRequest";

const topic = (...ids: string[]) => ({
  context_id: "t1",
  title: "A topic",
  more: false,
  requests: ids.map((id) => ({
    run_id: id,
    conversation_id: "c1",
    question: id,
    status: "succeeded",
    created_at: "2026-12-25T10:00:00Z",
    versions: [],
  })),
});

describe("what takes the place of a deleted request", () => {
  it("is the one after it, or before it when it was the last", () => {
    expect(insteadOf(topic("a", "b", "c"), "b")?.run_id).toBe("c");
    expect(insteadOf(topic("a", "b", "c"), "c")?.run_id).toBe("b");
  });

  it("is nothing when it was alone, or when its topic is not known", () => {
    expect(insteadOf(topic("a"), "a")).toBeNull();
    expect(insteadOf(topic("a"), "z")).toBeNull();
    expect(insteadOf(undefined, "a")).toBeNull();
  });
});
