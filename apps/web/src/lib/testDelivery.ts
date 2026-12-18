import type { Schemas } from "@bragnan/sdk";

type Delivery = Schemas["NotificationDelivery"];

/** What the test says about a failure: a key of `notificationSettings.try.reasons`. */
export type TestReason =
  | "expired"
  | "unauthorized"
  | "rejected"
  | "serverError"
  | "unreachable"
  | "rateLimited"
  | "mailAccount"
  | "mailRefused"
  | "window"
  | "other";

/** One line of a test's result: a browser, a phone, a chat or the mailbox. */
export type TestLine = {
  key: string;
  channel: "push" | "email" | "chat";
  /** The device or chat; null when the line is about the whole channel. */
  name: string | null;
  here: boolean;
  state: "waiting" | "late" | "delivered" | "arrived" | "failed";
  reason?: TestReason;
  status?: number;
};

/** Codes whose words name the answer of the push service: without one they say nothing. */
const WITH_STATUS = new Set<TestReason>(["unauthorized", "rejected", "serverError"]);

function reasonOf(channel: TestLine["channel"], code: string | null | undefined, status?: number | null) {
  const reason = ((): TestReason => {
    if (code === "rate_limited") return "rateLimited";
    if (channel === "email")
      return code === "rejected" || code === "invalid_address" ? "mailRefused" : "mailAccount";
    if (channel === "chat") return code === "window_closed" ? "window" : "other";
    switch (code) {
      case "expired":
      case "unauthorized":
      case "rejected":
      case "unreachable":
        return code;
      case "server_error":
        return "serverError";
      default:
        return "other";
    }
  })();
  return WITH_STATUS.has(reason) && !status ? "other" : reason;
}

export const finished = (deliveries: readonly Delivery[]) => deliveries.every((d) => d.status !== "pending");

/**
 * The truth about a test, line by line. `here` is this browser's device id; `arrived` says that its
 * service worker got the message, the only proof that it came all the way; `late`: nobody waits any more.
 */
export function testLines(
  deliveries: readonly Delivery[],
  { here, arrived, late }: { here: string | null; arrived: boolean; late: boolean },
): TestLine[] {
  return deliveries.flatMap((d): TestLine[] => {
    const channel = d.channel as TestLine["channel"];
    if (d.status === "pending")
      return [{ key: channel, channel, name: null, here: false, state: late ? "late" : "waiting" }];
    if (!d.outcomes.length)
      return [
        {
          key: channel,
          channel,
          name: null,
          here: false,
          ...(d.status === "sent"
            ? { state: "delivered" as const }
            : { state: "failed" as const, reason: reasonOf(channel, d.reason) }),
        },
      ];
    return d.outcomes.map((o, i) => {
      const mine = channel === "push" && !!o.id && o.id === here;
      return {
        key: `${channel}:${o.id ?? i}`,
        channel,
        name: o.name ?? null,
        here: mine,
        ...(o.delivered
          ? { state: mine && arrived ? ("arrived" as const) : ("delivered" as const) }
          : {
              state: "failed" as const,
              reason: reasonOf(channel, o.reason, o.status),
              status: o.status ?? undefined,
            }),
      };
    });
  });
}
