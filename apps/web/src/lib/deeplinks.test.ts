import { describe, expect, it } from "vitest";
import { subjectFromUrl } from "./deeplinks";

describe("subjectFromUrl", () => {
  it("reads task links and ignores anything else", () => {
    const id = "0192f0aa-1111-7222-8333-444455556666";
    expect(subjectFromUrl(`https://b.example/?task=${id}`)).toEqual({ kind: "task", id });
    expect(subjectFromUrl(`/?task=${id}`)).toEqual({ kind: "task", id });
    expect(subjectFromUrl("/?task=../../admin")).toBeNull();
    expect(subjectFromUrl(`/?automation=${id}`)).toEqual({ kind: "automation", id });
    expect(subjectFromUrl("/?automation=x")).toBeNull();
    expect(subjectFromUrl(`/?file=${id}`)).toEqual({ kind: "file", id });
    expect(subjectFromUrl("/")).toBeNull();
  });
});
