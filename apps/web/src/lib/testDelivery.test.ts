import { describe, expect, it } from "vitest";
import { finished, testLines } from "./testDelivery";

const waiting = { here: null, arrived: false, late: false };
const outcome = { delivered: false, removed: false };

describe("the result of a test notification", () => {
  it("waits for the worker, and stops believing in it", () => {
    const pending = [{ channel: "push", status: "pending", outcomes: [] }];
    expect(finished(pending)).toBe(false);
    expect(testLines(pending, waiting)[0]!.state).toBe("waiting");
    expect(testLines(pending, { ...waiting, late: true })[0]!.state).toBe("late");
  });

  it("has one line for each device, with its own outcome", () => {
    const lines = testLines(
      [
        {
          channel: "push",
          status: "sent",
          outcomes: [
            { ...outcome, id: "a", name: "Firefox · Linux", delivered: true },
            { ...outcome, id: "b", name: "Chrome · Android", reason: "expired", status: 410, removed: true },
            { ...outcome, id: "c", name: "Safari · macOS", reason: "unauthorized", status: 403 },
          ],
        },
        { channel: "email", status: "failed", reason: "auth_failed", outcomes: [] },
      ],
      { here: "a", arrived: true, late: false },
    );
    expect(lines.map((l) => [l.name, l.here, l.state, l.reason, l.status])).toEqual([
      ["Firefox · Linux", true, "arrived", undefined, undefined],
      ["Chrome · Android", false, "failed", "expired", 410],
      ["Safari · macOS", false, "failed", "unauthorized", 403],
      [null, false, "failed", "mailAccount", undefined],
    ]);
  });

  it("only says arrived for this browser, once its service worker got the message", () => {
    const sent = [
      {
        channel: "push",
        status: "sent",
        outcomes: [{ ...outcome, id: "a", name: "Firefox", delivered: true }],
      },
    ];
    expect(testLines(sent, { here: "a", arrived: false, late: false })[0]!.state).toBe("delivered");
    expect(testLines(sent, { here: "b", arrived: true, late: false })[0]!.state).toBe("delivered");
  });

  it("never shows a code it has no words for", () => {
    const failed = (channel: string, reason: string) =>
      testLines([{ channel, status: "failed", reason, outcomes: [] }], waiting)[0]!.reason;
    expect(failed("push", "vapid")).toBe("other");
    expect(failed("push", "server_error")).toBe("other"); // no answer to name
    expect(failed("push", "rate_limited")).toBe("rateLimited");
    expect(failed("email", "tls")).toBe("mailAccount");
    expect(failed("email", "rejected")).toBe("mailRefused");
    expect(failed("chat", "unavailable")).toBe("other");
  });
});
