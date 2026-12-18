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
    expect(subjectFromUrl("/?app=org.example.weather")).toEqual({ kind: "app", id: "org.example.weather" });
    expect(subjectFromUrl("/?app=javascript:alert(1)")).toBeNull();
    expect(subjectFromUrl("/?app=weather")).toBeNull();
    expect(subjectFromUrl(`/?subject=${id}`)).toEqual({ kind: "inbox_subject", id });
    expect(subjectFromUrl("/?subject=reminders")).toBeNull();
    expect(subjectFromUrl("/")).toBeNull();
  });
});
