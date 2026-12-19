import { describe, expect, it } from "vitest";
import { filterOptions, hasSearch, type OptionData, SEARCH_FROM } from "./options";

const people: OptionData = [
  { group: "Family", items: [{ value: "1", label: "José Lovelace" }] },
  {
    group: "Work",
    items: [
      { value: "2", label: "Ada", hint: "Analyst" },
      { value: "3", label: "Bob", keywords: "robert" },
    ],
  },
  { value: "4", label: "Someone else", always: true },
];
const values = (search: string) =>
  filterOptions(people, search).flatMap((x) => ("group" in x ? x.items.map((i) => i.value) : [x.value]));

describe("the options of a list", () => {
  it("are found whatever the accents and the case, in any order of words", () => {
    expect(values("JOSE")).toEqual(["1", "4"]);
    expect(values("love jos")).toEqual(["1", "4"]);
  });

  it("are found by their hint, their other words and their group", () => {
    expect(values("analyst")).toEqual(["2", "4"]);
    expect(values("robert")).toEqual(["3", "4"]);
    expect(values("work")).toEqual(["2", "3", "4"]);
  });

  it("leave no empty group, and keep the option that is always there", () => {
    expect(filterOptions(people, "nobody")).toEqual([people[2]]);
    expect(values("")).toEqual(["1", "2", "3", "4"]);
  });

  it("can be searched once there are enough of them, groups included", () => {
    expect(hasSearch(people)).toBe(false);
    expect(hasSearch(Array.from({ length: SEARCH_FROM }, (_, i) => ({ value: `${i}`, label: `${i}` })))).toBe(
      true,
    );
  });
});
