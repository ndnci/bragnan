import { describe, expect, it } from "vitest";
import { versionsBetween } from "./text";

const all = ["2.1.0", "2.0.0", "1.1.0", "1.0.0"].map((version) => ({ version }));
const between = (from: string | null, to: string) => versionsBetween(all, from, to).map((v) => v.version);

describe("versionsBetween", () => {
  it("gives the version an update brings and those it skips", () => {
    expect(between("1.0.0", "2.0.0")).toEqual(["2.0.0", "1.1.0"]);
    expect(between("2.0.0", "2.1.0")).toEqual(["2.1.0"]);
  });

  it("gives only the new version when the one installed is not listed", () => {
    expect(between("0.9.0", "2.1.0")).toEqual(["2.1.0"]);
    expect(between(null, "1.1.0")).toEqual(["1.1.0"]);
  });

  it("gives nothing for a version that is not listed", () => {
    expect(between("1.0.0", "3.0.0")).toEqual([]);
  });
});
