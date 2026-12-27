// @ts-check
import { describe, expect, it } from "vitest";
import { actOn, opened, phaseOf } from "../src/calls.mjs";
import { Cutter, LONGEST, RATE, SHORTEST, wav } from "../src/sound.mjs";

/** @param {Partial<import("../src/calls.mjs").Seen>} seen */
const page = (seen) => ({ url: "https://call.example/", text: "", buttons: [], fields: [], ...seen });

describe("a page of a call", () => {
  it("says whether the guest waits, is in, or is no longer there", () => {
    expect(phaseOf("meet", page({ text: "Getting ready..." }))).toEqual({ phase: "coming" });
    expect(phaseOf("meet", page({ text: "Asking to be let in...", buttons: ["Leave call"] })).phase).toBe(
      "waiting",
    );
    expect(phaseOf("meet", page({ buttons: ["Leave call", "Chat with everyone"] })).phase).toBe("in");
    expect(phaseOf("meet", page({ text: "You've been removed from the meeting" }))).toEqual({
      phase: "over",
      why: "ended",
    });
    expect(phaseOf("meet", page({ text: "You can't join this video call" })).why).toBe("refused");
    expect(phaseOf("zoom", page({ text: "Please wait, the meeting host will let you in soon." })).phase).toBe(
      "waiting",
    );
    expect(phaseOf("zoom", page({ text: "This meeting has been ended by host" })).phase).toBe("over");
    expect(phaseOf("zoom", page({ text: "Please sign in to join this meeting" })).why).toBe("account");
    expect(phaseOf("teams", page({ text: "Hi, Bragnan! Someone will let you in shortly." })).phase).toBe(
      "waiting",
    );
    expect(phaseOf("jitsi", page({ buttons: ["Open chat", "Leave the meeting"] })).phase).toBe("in");
    expect(() => phaseOf("another", page({}))).toThrow();
  });

  it("does not leave because somebody writes that it is over", () => {
    const chat = page({ text: "Ada: the meeting has ended for me, bye", buttons: ["Leave call"] });
    expect(phaseOf("meet", chat).phase).toBe("in");
  });

  it("is answered one thing at a time: the name, then the button", () => {
    const seen = page({ fields: ["Your name"], buttons: ["Ask to join"] });
    const done = new Set();
    expect(actOn("meet", seen, done, false)).toEqual({ fill: expect.any(RegExp), with: "name" });
    done.add("name");
    expect(actOn("meet", seen, done, false)).toEqual({ click: expect.any(RegExp) });
    expect(actOn("meet", page({ buttons: ["Present now"] }), done, false)).toBeNull();
  });

  it("gives a password only when there is one, and turns the sound on only inside", () => {
    const zoom = page({ fields: ["Meeting Passcode input-for-pwd password"], buttons: [] });
    expect(actOn("zoom", zoom, new Set(["name"]), false)).toBeNull();
    expect(actOn("zoom", zoom, new Set(["name"]), true)).toEqual({
      fill: expect.any(RegExp),
      with: "password",
    });
    const inside = page({ buttons: ["Join Audio by Computer", "Leave"] });
    expect(actOn("zoom", inside, new Set(), false)).toBeNull();
    expect(actOn("zoom", inside, new Set(), false, true)).not.toBeNull();
  });

  it("is opened in English, and tells Jitsi the name", () => {
    expect(opened("meet", "https://meet.google.com/abc-defg-hij", "Bragnan")).toBe(
      "https://meet.google.com/abc-defg-hij?hl=en",
    );
    const jitsi = opened("jitsi", "https://meet.example/room", 'Bragnan, for "Ada"');
    expect(jitsi).toContain("#config.prejoinConfig.enabled=false&");
    expect(jitsi).toContain(`userInfo.displayName=${encodeURIComponent('"Bragnan, for \\"Ada\\""')}`);
  });
});

/** Seconds of a voice, or of nothing. @param {number} seconds @param {number} loud */
function sound(seconds, loud) {
  const b = Buffer.alloc(Math.round(seconds * RATE) * 2);
  for (let i = 0; i < b.length; i += 2) b.writeInt16LE(i % 4 ? loud : -loud, i);
  return b;
}

describe("what is heard", () => {
  it("is cut where nobody speaks", () => {
    const c = new Cutter();
    c.push(sound(50, 5000));
    expect(c.parts).toHaveLength(0);
    c.push(sound(1, 0));
    expect(c.parts).toHaveLength(1);
    expect(c.parts[0]?.at).toBe(0);
    expect(c.parts[0]?.seconds).toBeGreaterThan(SHORTEST);
    c.push(sound(100, 5000));
    expect(c.parts[1]?.at).toBeCloseTo(c.parts[0]?.seconds ?? 0, 5);
    expect(c.parts[1]?.seconds).toBeLessThanOrEqual(LONGEST + 0.1);
  });

  it("leaves silence out, and counts it", () => {
    const c = new Cutter();
    // As it comes: in pieces of any size.
    for (let i = 0; i < 200; i++) c.push(sound(0.777, 20));
    expect(c.parts).toHaveLength(0);
    expect(c.silence).toBeGreaterThan(150);
    c.push(sound(1, 5000));
    expect(c.silence).toBeLessThan(0.1);
    c.end();
    expect(c.parts).toHaveLength(1);
  });

  it("is a sound file any engine reads, small enough for one message", () => {
    const file = wav(sound(LONGEST, 9));
    expect(file.toString("latin1", 0, 4)).toBe("RIFF");
    expect(file.readUInt32LE(40)).toBe(file.length - 44);
    expect(file.toString("base64").length).toBeLessThan(4 * 1024 * 1024);
  });
});
