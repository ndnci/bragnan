import { describe, expect, it } from "vitest";
import {
  draftOf,
  isComplete,
  problemOf,
  readAsks,
  replyOf,
  siteOfPage,
  type QuestionField,
  type ServerAsks,
} from "./question";

const field = (f: Partial<QuestionField> & Pick<QuestionField, "name" | "kind">): QuestionField => ({
  title: f.name,
  required: false,
  choices: [],
  ...f,
});

const asks: ServerAsks = {
  server: "Tables",
  questions: [
    {
      key: "when",
      message: "When, and for how many?",
      fields: [
        field({ name: "day", kind: "date", required: true }),
        field({ name: "seats", kind: "integer", required: true, min: 1, max: 8, default: 2 }),
        field({ name: "at", kind: "date_time" }),
        field({
          name: "where",
          kind: "choice",
          choices: [{ value: "in", title: "Inside" }],
          default: "nowhere",
        }),
        field({ name: "quiet", kind: "switch", default: true }),
        field({ name: "note", kind: "text" }),
      ],
    },
  ],
};

describe("a question of a service", () => {
  it("starts with what the service proposes, when it is one of its choices", () => {
    expect(draftOf(asks)).toEqual({
      when: { day: "", seats: 2, at: "", where: null, quiet: true, note: "" },
    });
  });

  it("is complete once what is required is there", () => {
    const draft = draftOf(asks);
    expect(isComplete(asks, draft)).toBe(false);
    draft.when!.day = "2027-01-02";
    expect(isComplete(asks, draft)).toBe(true);
    draft.when!.seats = 9;
    expect(isComplete(asks, draft)).toBe(false);
  });

  it("sends what was filled in, and nothing for the rest", () => {
    const draft = draftOf(asks);
    Object.assign(draft.when!, { day: "2027-01-02", at: "2027-01-02T19:30", note: "  " });
    expect(replyOf(asks, draft)).toEqual({
      when: { day: "2027-01-02", seats: 2, at: new Date("2027-01-02T19:30").toISOString(), quiet: true },
    });
  });

  it("says what is wrong with a field", () => {
    const of = (kind: QuestionField["kind"], v: never | string | number | string[], more = {}) =>
      problemOf(field({ name: "x", kind, required: true, ...more }), v);
    expect(of("text", " ")).toBe("required");
    expect(of("text", "a", { min: 2 })).toBe("out_of_range");
    expect(of("email", "ada")).toBe("invalid");
    expect(of("email", "ada@example.test")).toBeNull();
    expect(of("url", "example.test")).toBe("invalid");
    expect(of("integer", 1.5)).toBe("invalid");
    expect(of("date_time", "2027-01-02")).toBe("required");
    expect(of("choices", ["a", "b"], { max: 1 })).toBe("out_of_range");
  });

  it("reads an event, and the site of a page", () => {
    expect(readAsks(asks)).toBe(asks);
    expect(readAsks(null)).toBeNull();
    expect(readAsks({ server: "x", questions: [] })).toBeNull();
    expect(siteOfPage("https://bank.example.org/pay?x=1")).toBe("bank.example.org");
  });
});
