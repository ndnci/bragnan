import { describe, expect, it } from "vitest";
import { appHere } from "./thisComputer";

const session = (id: string, more = {}) => ({
  id,
  kind: "desktop",
  current: false,
  ...more,
});

describe("the computer this page is on", () => {
  it("is the app whose window shows the page", () => {
    expect(appHere([session("a"), session("b", { current: true })], "a")?.id).toBe("b");
  });
  it("is the app this browser connected, while it is connected", () => {
    expect(appHere([session("a"), session("b")], "a")?.id).toBe("a");
    expect(appHere([session("b")], "a")).toBeUndefined();
  });
  it("is not known from the session of a browser", () => {
    expect(appHere([session("a", { kind: "browser", current: true })], null)).toBeUndefined();
  });
});
