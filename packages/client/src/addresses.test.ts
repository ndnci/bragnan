import { describe, expect, it } from "vitest";
import { isAppAddress } from "./addresses";
import { parseInline } from "./markdown";

const ID = "0195f1d2-7c11-7a51-8a7b-0242ac120002";

describe("the addresses of the app", () => {
  it("knows its screens, and nothing else", () => {
    for (const yes of [
      "/files",
      `/files/${ID}/edit`,
      `/files/drives/${ID}/a/b`,
      `/tables/${ID}/rows/${ID}`,
      `/requests/${ID}/helpers/${ID}`,
      "/calendar/day/2026-12-22",
      "/admin/network",
    ])
      expect(isAppAddress(yes), yes).toBe(true);
    for (const no of [
      "",
      "files",
      "//evil.example",
      "/nowhere",
      "/files/one",
      "/files/",
      "/files?x=1",
      "/files/../x",
      "javascript:alert(1)",
    ])
      expect(isAppAddress(no), no).toBe(false);
  });

  it("makes links of them in an answer only", () => {
    const text = "[Files](/files)";
    expect(parseInline(text, { app: true })).toEqual([
      { kind: "link", href: "/files", content: [{ kind: "text", text: "Files" }] },
    ]);
    // The page of an app of the catalog names no screen of this Bragnan.
    expect(parseInline(text)).toEqual([{ kind: "text", text: "Files" }]);
    expect(parseInline("[here](/nowhere)", { app: true })).toEqual([{ kind: "text", text: "here" }]);
  });
});
