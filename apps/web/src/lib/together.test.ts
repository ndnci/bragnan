import type { Writer } from "@bragnan/client/together";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { seedOf, Together, type Hearer, type Place, type RoomInfo, type Wire } from "./together";

/** A room of the server, in memory: changes in order, each told to everyone, whoever sent it. */
class FakeRoom {
  readonly info: RoomInfo = { id: "room", version: 1, seq: 1, saved_seq: 1 };
  changes: { seq: number; data: string }[];
  readonly heard: { client: string; gone: boolean }[] = [];
  private readonly ears = new Set<(event: string, data: string) => void>();
  down = false;

  constructor(text: string) {
    this.changes = [{ seq: 1, data: seedOf(Y, text) }];
  }

  tell(event: string, data: unknown) {
    for (const ear of [...this.ears]) ear(event, JSON.stringify(data));
  }

  wire(name: string): Wire {
    return {
      change: (_room, data, whole) => {
        if (this.down) return Promise.reject(new Error("no network"));
        const seq = ++this.info.seq;
        if (whole !== undefined) this.changes = this.changes.filter((c) => c.seq > whole);
        this.changes.push({ seq, data });
        this.tell("change", { seq, data });
        return Promise.resolve(seq);
      },
      saved: (_room, version, seq) => {
        this.info.saved_seq = seq;
        this.info.version = version;
        this.tell("saved", { version, seq });
        return Promise.resolve();
      },
      here: (_room, client, at, gone) => {
        this.heard.push({ client, gone });
        this.tell("here", { client, name, at, gone });
      },
      listen: (_room, on) => {
        this.ears.add(on);
        for (const c of this.changes) on("change", JSON.stringify(c));
        return { close: () => this.ears.delete(on) };
      },
    };
  }
}

interface Editor {
  text: string;
  place: Place | null;
  writers: Writer[];
  saved: number[];
  over: number;
  cut: boolean;
  room: Together;
}

async function opens(server: FakeRoom, name: string): Promise<Editor> {
  const e = { text: "", place: null, writers: [], saved: [], over: 0, cut: false } as unknown as Editor;
  const hearer: Hearer = {
    onText: (text, place) => {
      e.text = text;
      if (place) e.place = place;
    },
    place: () => e.place,
    onWriters: (writers) => (e.writers = writers),
    onSaved: (version) => e.saved.push(version),
    onOver: () => e.over++,
    onCut: (cut) => (e.cut = cut),
  };
  e.room = new Together(Y, { ...server.info }, hearer, server.wire(name));
  e.text = await e.room.ready();
  return e;
}

/** Types in an editor as in a field: the text changes there first. */
function types(e: Editor, at: number, words: string, remove = 0) {
  e.text = e.text.slice(0, at) + words + e.text.slice(at + remove);
  e.place = { start: at + words.length, end: at + words.length };
  e.room.write(e.text, at + words.length);
}

describe("a text written by several people", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("is the same for everyone, whoever typed first, and each cursor stays with its words", async () => {
    const server = new FakeRoom("Trip to Porto\n");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    expect([ada.text, bob.text]).toEqual(["Trip to Porto\n", "Trip to Porto\n"]);
    // Both type before anything leaves.
    types(ada, 0, "Our ");
    types(bob, 14, "Friday");
    await vi.advanceTimersByTimeAsync(1_000);
    expect(ada.text).toBe("Our Trip to Porto\nFriday");
    expect(bob.text).toBe(ada.text);
    expect([ada.place?.start, bob.place?.start]).toEqual([4, 24]);
  });

  it("gives the text one enters with once, and leaves the cursor where it is", async () => {
    const onText = vi.fn();
    const place = vi.fn(() => ({ start: 0, end: 0 }));
    const nothing = () => undefined;
    const hearer = { onText, place, onWriters: nothing, onSaved: nothing, onOver: nothing, onCut: nothing };
    const server = new FakeRoom("Trip to Porto\n");
    const room = new Together(Y, { ...server.info }, hearer, server.wire("Ada"));
    expect(await room.ready()).toBe("Trip to Porto\n");
    expect([onText, place].map((f) => f.mock.calls.length)).toEqual([0, 0]);
    types(await opens(server, "Bob"), 14, "Friday");
    await vi.advanceTimersByTimeAsync(1_000);
    expect(onText.mock.calls).toEqual([["Trip to Porto\nFriday", { start: 0, end: 0 }]]);
  });

  it("takes back what was typed here alone", async () => {
    const server = new FakeRoom("");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    types(ada, 0, "Hello");
    await vi.advanceTimersByTimeAsync(1_000);
    types(bob, 5, " world");
    await vi.advanceTimersByTimeAsync(1_000);
    ada.room.undo();
    expect(ada.text).toBe(" world");
    ada.room.redo();
    await vi.advanceTimersByTimeAsync(1_000);
    expect([ada.text, bob.text]).toEqual(["Hello world", "Hello world"]);
  });

  it("shows who is there, where they are, and who left", async () => {
    const server = new FakeRoom("one two");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    expect([ada.writers[0]?.name, bob.writers[0]?.name]).toEqual(["Bob", "Ada"]);
    bob.room.moved(4);
    await vi.advanceTimersByTimeAsync(500);
    expect(ada.room.whereIs(ada.writers[0]!)).toBe(4);
    types(ada, 0, "zero ");
    expect(ada.room.whereIs(ada.writers[0]!)).toBe(9);
    bob.room.close();
    expect(ada.writers).toEqual([]);
    // Alone, nothing is said any more.
    const said = server.heard.length;
    ada.room.moved(2);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(server.heard.length).toBe(said);
  });

  it("keeps what is typed while the network is away, and sends it after", async () => {
    const server = new FakeRoom("");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    server.down = true;
    types(ada, 0, "in the train");
    await vi.advanceTimersByTimeAsync(5_000);
    expect([ada.cut, bob.text]).toEqual([true, ""]);
    server.down = false;
    await vi.advanceTimersByTimeAsync(20_000);
    expect([ada.cut, bob.text]).toEqual([false, "in the train"]);
  });

  it("saves what everyone wrote, and says it to the others", async () => {
    const server = new FakeRoom("");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    types(bob, 0, "from Bob");
    await vi.advanceTimersByTimeAsync(1_000);
    types(ada, 0, "Ada, ");
    const { text, seq } = await ada.room.settle();
    expect(text).toBe("Ada, from Bob");
    expect(seq).toBe(server.info.seq);
    await ada.room.saved(2, seq);
    expect([bob.saved, bob.room.version]).toEqual([[2], 2]);
  });

  it("waits for the end of a word being composed", async () => {
    const server = new FakeRoom("");
    const [ada, bob] = [await opens(server, "Ada"), await opens(server, "Bob")];
    ada.room.hold(true);
    types(bob, 0, "Hi");
    await vi.advanceTimersByTimeAsync(1_000);
    expect(ada.text).toBe("");
    ada.room.hold(false);
    expect(ada.text).toBe("Hi");
  });

  it("puts all the changes in one after many, and whoever comes later has the whole text", async () => {
    const server = new FakeRoom("");
    const ada = await opens(server, "Ada");
    for (let i = 0; i < 260; i++) {
      types(ada, i, String(i % 10));
      await vi.advanceTimersByTimeAsync(300);
    }
    expect(server.changes.length).toBeLessThan(80);
    expect((await opens(server, "Bob")).text).toBe(ada.text);
    expect(ada.text.length).toBe(260);
  });

  it("ends when the room gives its place to another", async () => {
    const server = new FakeRoom("");
    const ada = await opens(server, "Ada");
    server.tell("over", {});
    server.tell("over", {});
    expect(ada.over).toBe(1);
  });
});
