import { afterEach, describe, expect, it, vi } from "vitest";
import { TalkPlayer, told, type TalkEvent, type TalkTurn } from "./talk";

const run = "0198c1de-0000-7000-8000-000000000001";
const after = (...events: TalkEvent[]) => events.reduce(told, [] as TalkTurn[]);

describe("what a talk shows", () => {
  it("puts what was said before its answer, even when it is written down later", () => {
    const turns = after(
      { type: "saying", turn: 1, text: "Hello" },
      { type: "saying", turn: 1, text: " Ada." },
      { type: "saying", turn: 2, text: "Yes?" },
      { type: "said", turn: 1, text: "Good morning", whole: true },
    );
    expect(turns).toEqual([
      { turn: 1, said: "Good morning", saying: "Hello Ada.", requests: [] },
      { turn: 2, said: "", saying: "Yes?", requests: [] },
    ]);
  });

  it("adds words as they come, and replaces them by the whole", () => {
    const words = after(
      { type: "said", turn: 1, text: "Good ", whole: false },
      { type: "said", turn: 1, text: "morning", whole: false },
    );
    expect(words[0]?.said).toBe("Good morning");
    expect(told(words, { type: "said", turn: 1, text: "Good evening", whole: true })[0]?.said).toBe(
      "Good evening",
    );
  });

  it("follows what Bragnan was asked", () => {
    const asked = after({ type: "asked", turn: 1, run_id: run, request: "My day" });
    const state = (turns: TalkTurn[]) => turns[0]?.requests[0]?.state;
    expect(state(asked)).toBe("working");
    const waits = told(asked, { type: "waits", run_id: run, waits: true });
    expect(state(waits)).toBe("waits");
    expect(state(told(waits, { type: "waits", run_id: run, waits: false }))).toBe("working");
    expect(state(told(waits, { type: "done", run_id: run, succeeded: true }))).toBe("done");
    expect(state(told(waits, { type: "done", run_id: run, succeeded: false }))).toBe("failed");
  });
});

describe("the voice of a talk", () => {
  afterEach(() => vi.restoreAllMocks());

  function context() {
    const sources: { start: ReturnType<typeof vi.fn>; stop: ReturnType<typeof vi.fn>; onended: unknown }[] =
      [];
    return {
      sources,
      currentTime: 10,
      destination: {},
      createBuffer: (_: number, length: number, rate: number) => ({
        duration: length / rate,
        getChannelData: () => new Float32Array(length),
      }),
      createBufferSource: () => {
        const source = { connect: vi.fn(), start: vi.fn(), stop: vi.fn(), onended: null, buffer: null };
        sources.push(source);
        return source;
      },
    };
  }

  it("plays the pieces one after the other, and says what it dropped", () => {
    const c = context();
    const speaking = vi.fn();
    const player = new TalkPlayer(c as unknown as AudioContext, speaking);
    // Half a second each.
    player.play(new ArrayBuffer(24_000));
    player.play(new ArrayBuffer(24_000));
    expect(c.sources.map((s) => s.start.mock.calls[0]?.[0] as number)).toEqual([10.06, 10.56]);
    c.currentTime = 10.56;
    expect(player.drop()).toBe(500);
    expect(c.sources[1]?.stop).toHaveBeenCalled();
    expect(speaking.mock.calls).toEqual([[true], [false]]);
    expect(player.drop()).toBe(0);
  });
});
