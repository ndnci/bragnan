import { ApiError } from "@bragnan/sdk";
import { describe, expect, it } from "vitest";
import { after, isAway, NOTHING_KNOWN, pace, shownOf, type Followed } from "./instanceState";

const says = (version: string, maintenance: Followed["maintenance"] = null) => ({ version, maintenance });
const update = { kind: "update", version: "1.2.4" };

describe("what a page knows of its server", () => {
  it("follows an update to its end", () => {
    let s = after(NOTHING_KNOWN, says("1.2.3"));
    expect([shownOf(s), pace(s)]).toEqual(["nothing", 30_000]);
    s = after(s, says("1.2.3", update));
    expect([shownOf(s), pace(s)]).toEqual(["finishing", 3_000]);
    // Said to be stopping, it is believed at the first silence, and why is kept.
    s = after(s, "away");
    expect(shownOf(s)).toBe("stopped");
    expect(s.maintenance).toEqual(update);
    s = after(s, says("1.2.4"));
    expect(shownOf(s)).toBe("renewed");
  });

  it("does not worry about one silence, and gives the page back as it was", () => {
    let s = after(NOTHING_KNOWN, says("1.2.3"));
    s = after(after(s, "away"), "away");
    expect(shownOf(s)).toBe("nothing");
    s = after(s, "away");
    expect(shownOf(s)).toBe("silent");
    expect(shownOf(after(s, says("1.2.3")))).toBe("nothing");
  });

  it("tells silence from a refusal", () => {
    expect([0, 502, 503].every((n) => isAway(new ApiError(n, undefined)))).toBe(true);
    expect([401, 403, 404].some((n) => isAway(new ApiError(n, undefined)))).toBe(false);
    const s = after(after(NOTHING_KNOWN, says("1.2.3", update)), "refused");
    expect(shownOf(s)).toBe("nothing");
  });
});
