import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { chatgptAccounts, readReturn, returnMessageKey } from "./subscriptions";

const en = JSON.parse(
  readFileSync(join(__dirname, "../../../../packages/i18n/messages/en.json"), "utf8"),
) as object;

function has(key: string): boolean {
  let node: unknown = en;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null || !(part in node)) return false;
    node = (node as Record<string, unknown>)[part];
  }
  return typeof node === "string";
}

describe("coming back from a subscription sign-in", () => {
  it("reads the outcome and the provider from the fragment", () => {
    expect(readReturn("#models=welcome&provider=chatgpt")).toEqual({
      outcome: "welcome",
      provider: "chatgpt",
    });
    expect(readReturn("#models=connected&provider=openrouter")).toEqual({
      outcome: "connected",
      provider: "openrouter",
    });
    expect(readReturn("#oauth=connected&section=mcp")).toBeNull();
    expect(readReturn("")).toBeNull();
    expect(readReturn("#models=<script>")).toBeNull();
  });

  it("says every outcome the server sends in words", () => {
    const outcomes = [
      "connected",
      "plan_off",
      "account_mismatch",
      "loopback_only",
      "denied",
      "expired",
      "refused",
      "unreachable",
      "invalid_response",
      "not_allowed",
      "failed",
    ];
    for (const outcome of outcomes) {
      for (const provider of ["chatgpt", "openrouter"] as const) {
        const key = returnMessageKey({ outcome, provider }, has);
        expect(has(key), `${provider} ${outcome}: ${key}`).toBe(true);
      }
    }
    expect(returnMessageKey({ outcome: "plan_off", provider: "chatgpt" }, has)).toBe(
      "settings.models.subs.outcome.chatgpt.plan_off",
    );
    expect(returnMessageKey({ outcome: "denied", provider: "openrouter" }, has)).toBe("oauth.outcome.denied");
    expect(returnMessageKey({ outcome: "something_new", provider: "chatgpt" }, has)).toBe(
      "oauth.outcome.failed",
    );
  });

  it("continues with the saved ChatGPT account that no longer answers", () => {
    const a = { id: "a", email: "a@example.org", connected: true };
    const b = { id: "b", email: "b@example.org", connected: false };
    expect(chatgptAccounts([a, b])).toEqual({ connected: a, saved: b });
    expect(chatgptAccounts([])).toEqual({ connected: undefined, saved: undefined });
  });
});

describe("server error codes of subscriptions", () => {
  it("have a message", () => {
    for (const code of ["sign_in_required", "personal_only", "loopback_only", "dev_vm_only", "not_allowed"]) {
      expect(has(`errors.fields.${code}`), code).toBe(true);
    }
  });
});
