import { describe, expect, it } from "vitest";
import type { ShownRequest } from "./store";
import { joined, threadOf, without, type ThreadRequest } from "./thread";
import { stillOne } from "./threadPlace";

const asked = (n: number, conversation = "c1"): ThreadRequest => ({
  run_id: `r${n}`,
  conversation_id: conversation,
  question: `Question ${n}`,
  status: "succeeded",
  created_at: `2026-12-25T10:${String(n).padStart(2, "0")}:00Z`,
  versions: [],
});
const topic = (requests: ThreadRequest[], more = false, id: string | null = "t1") => ({
  context_id: id,
  title: "A topic",
  requests,
  more,
});
const shown = (n: number, rest: Partial<ShownRequest> = {}): ShownRequest => ({
  id: `r${n}`,
  question: `Question ${n}`,
  conversationId: "c1",
  ...rest,
});
const ids = (requests: readonly ThreadRequest[]) => requests.map((r) => r.run_id);

describe("the requests of a thread", () => {
  it("keeps the older ones that were read, and drops those that left the topic", () => {
    const known = [asked(1), asked(2), asked(3), asked(4)];
    expect(ids(joined(known, [asked(3), asked(5)]))).toEqual(["r1", "r2", "r3", "r5"]);
    expect(joined(known, [])).toEqual([]);
  });

  it("leaves out what was deleted since it was read", () => {
    const list = topic([asked(1), asked(2), asked(3)]);
    expect(ids(without(list, new Set(["r2"])).requests)).toEqual(["r1", "r3"]);
    expect(without(list, new Set(["r9"]))).toBe(list);
  });

  it("goes on with the one just sent before the server has filed it", () => {
    const was = threadOf(null, shown(2), topic([asked(1), asked(2)], true));
    const sent = threadOf(was, shown(3, { fresh: true }), undefined);
    expect(ids(sent.requests)).toEqual(["r1", "r2", "r3"]);
    expect(sent.more).toBe(true);
    // The same list while nothing changes: it is not drawn again.
    expect(threadOf(sent, shown(3, { fresh: true }), undefined)).toBe(sent);
    const filed = threadOf(sent, shown(3), topic([asked(1), asked(2), asked(3)], true));
    expect(threadOf(filed, shown(3), topic([asked(1), asked(2), asked(3)], true))).toBe(filed);
  });

  it("puts a message asked again in the place of the first one, then keeps what the server gives of that version", () => {
    const was = threadOf(null, shown(3), topic([asked(1), asked(2), asked(3)]));
    const again = threadOf(was, shown(4, { fresh: true, edits: "r2" }), undefined);
    expect(ids(again.requests)).toEqual(["r1", "r4"]);
    const read = threadOf(again, shown(4), topic([asked(1), asked(4)]), again.asOf + 1);
    expect(ids(read.requests)).toEqual(["r1", "r4"]);
    // The first message of all: nothing of the other version stays before it.
    const first = threadOf(was, shown(5, { fresh: true, edits: "r1" }), undefined);
    expect(ids(threadOf(first, shown(5), topic([asked(5)]), first.asOf + 1).requests)).toEqual(["r5"]);
  });

  it("does not lose the last ones to what was kept from before them", () => {
    const first = threadOf(null, shown(1), topic([asked(1)]), 1000);
    const sent = threadOf(first, shown(2, { fresh: true }), undefined);
    const both = threadOf(sent, shown(2), topic([asked(1), asked(2)]), sent.asOf + 1);
    // The first one again: its topic was read when it was alone.
    expect(threadOf(both, shown(1), topic([asked(1)]), 1000)).toBe(both);
    // Read again, the server is right: the last one was moved elsewhere.
    expect(ids(threadOf(both, shown(1), topic([asked(1)]), both.asOf + 1).requests)).toEqual(["r1"]);
  });

  it("is another thread when the request is filed elsewhere", () => {
    const was = threadOf(null, shown(2), topic([asked(1), asked(2)]));
    const elsewhere = threadOf(was, shown(3, { fresh: true }), topic([asked(3)], false, "t2"));
    expect(ids(elsewhere.requests)).toEqual(["r3"]);
  });

  it("starts alone when it is opened from somewhere else", () => {
    const was = threadOf(null, shown(2), topic([asked(1), asked(2)]));
    expect(ids(threadOf(was, shown(9, { conversationId: "c9" }), undefined).requests)).toEqual(["r9"]);
  });

  it("does not offer older ones again once the first was reached", () => {
    const all = { ...threadOf(null, shown(3), topic([asked(2), asked(3)], true)), more: false };
    all.requests = [asked(1), ...all.requests];
    const now = threadOf(all, shown(4), topic([asked(3), asked(4)], true));
    expect(ids(now.requests)).toEqual(["r1", "r2", "r3", "r4"]);
    expect(now.more).toBe(false);
  });
});

describe("what stays still in a thread", () => {
  const edge = (run: string, top: number, bottom: number) => ({ run, top, bottom });
  it("is the first exchange that starts on screen", () => {
    expect(stillOne([edge("a", -300, 40), edge("b", 60, 500), edge("c", 520, 900)], 600)).toEqual({
      run: "b",
      offset: 60,
    });
  });
  it("is the one that fills it otherwise", () => {
    expect(stillOne([edge("a", -900, -10), edge("b", -5, 2000), edge("c", 2020, 2500)], 600)).toEqual({
      run: "b",
      offset: -5,
    });
    expect(stillOne([], 600)).toBeNull();
  });
});
