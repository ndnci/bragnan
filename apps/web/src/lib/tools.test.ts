import en from "@bragnan/i18n/messages/en.json";
import { describe, expect, it } from "vitest";
import { TOOL_GROUPS } from "./tools";

// `crates/agent/tests/tool_names.rs` checks that the catalog has every tool there is.
describe("the built-in tools", () => {
  it("are each in one subject", () => {
    const grouped = Object.values(TOOL_GROUPS).flat();
    expect([...grouped].sort()).toEqual(Object.keys(en.tools.names).sort());
  });

  it("each say what they do", () => {
    expect(Object.keys(en.tools.about)).toEqual(Object.keys(en.tools.names));
  });

  it("each say in full what they may do, where people decide it", () => {
    expect(Object.keys(en.tools.details)).toEqual(Object.keys(en.tools.names));
    for (const [tool, text] of Object.entries(en.tools.details)) {
      const short = en.tools.about[tool as keyof typeof en.tools.about];
      expect(text.length, tool).toBeGreaterThan(short.length);
    }
  });
});
