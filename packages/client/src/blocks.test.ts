import { describe, expect, it } from "vitest";
import { blockedOf, blockWays } from "./blocks";

const full = { kind: "sandbox_programs", used: 2, limit: 2 };

describe("what is full", () => {
  it("offers the setting to whoever runs the server, and only when there is room", () => {
    const roomy = blockWays({ ...full, recommended: 4 }, true)!;
    expect(roomy.buttons).toEqual([{ way: "raise", path: "/admin/instance" }]);
    expect(roomy).toMatchObject({ room: 4, ask: false, wait: true });
    expect(blockWays({ ...full, recommended: 2 }, true)).toMatchObject({ buttons: [], room: 0, ask: false });
  });

  it("tells the others whom to ask, without a screen they cannot open", () => {
    expect(blockWays({ ...full, recommended: 4 }, false)).toMatchObject({
      buttons: [],
      room: null,
      ask: true,
    });
    expect(blockWays({ kind: "worker_full" }, false)!.buttons).toEqual([]);
    expect(blockWays({ kind: "storage_quota" }, false)!.buttons).toEqual([{ way: "free", path: "/files" }]);
  });

  it("leaves out what a newer server says", () => {
    expect(blockWays({ kind: "tea_time" }, true)).toBeNull();
    expect(blockedOf({ kind: "tea_time" })).toBeNull();
    expect(blockedOf(null)).toBeNull();
    expect(blockedOf(full)).toEqual({ ...full, recommended: null });
  });
});
