import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { administers, can, opens, PROVIDED, sectionsFor } from "./access";
import { ADMINISTRATION, CAPABILITIES } from "./capabilities";
import { settingsTabs } from "./settingsTabs";

const root = join(__dirname, "../../../..");
const rust = readFileSync(join(root, "crates/core/src/access.rs"), "utf8");
const messages = JSON.parse(readFileSync(join(root, "packages/i18n/messages/en.json"), "utf8")) as {
  roles: {
    capabilities: Record<string, unknown>;
    names: Record<string, string>;
    descriptions: Record<string, string>;
  };
};

describe("what roles allow", () => {
  it("is the server's closed list, in its order, with a text for each", () => {
    const server = [...rust.matchAll(/^ {4}\w+ = "(\w+)", (true|false);/gm)];
    expect(server.map((m) => m[1])).toEqual([...CAPABILITIES]);
    expect(server.filter((m) => m[2] === "true").map((m) => m[1])).toEqual([...ADMINISTRATION]);
    expect(Object.keys(messages.roles.capabilities)).toEqual([...CAPABILITIES]);
  });

  it("has a name and a description for each role that comes with Bragnan", () => {
    const names = Object.keys(messages.roles.names).filter((k) => k !== "custom");
    expect(names).toEqual([...PROVIDED]);
    expect(Object.keys(messages.roles.descriptions)).toEqual([...PROVIDED]);
  });

  it("opens each section of Administration with one capability, and the others to everyone", () => {
    for (const { id, panel, needs } of settingsTabs) {
      if (panel === "account") {
        expect(opens({ capabilities: [] }, id), id).toBe(true);
        continue;
      }
      expect(ADMINISTRATION, id).toContain(needs);
      expect(opens({ capabilities: [] }, id), id).toBe(false);
      expect(opens({ capabilities: [needs!] }, id), id).toBe(true);
    }
  });

  it("shows the subscription to the owner of an instance that a service hosts, and to nobody else", () => {
    const shown = (capabilities: string[], hosting_subscription: boolean) =>
      sectionsFor({ role: { capabilities }, hosting_subscription }).some((t) => t.id === "subscription");
    expect(shown([...CAPABILITIES], true)).toBe(true);
    expect(shown([...CAPABILITIES], false)).toBe(false);
    expect(shown(["people", "server"], true)).toBe(false);
    expect(sectionsFor(undefined).every((t) => t.panel === "account")).toBe(true);
  });

  it("allows nothing while the role is not known", () => {
    expect(can(undefined, "ask")).toBe(false);
    expect(administers(null)).toBe(false);
    expect(administers({ capabilities: ["ask", "payments"] })).toBe(false);
    expect(administers({ capabilities: ["audit"] })).toBe(true);
  });
});
