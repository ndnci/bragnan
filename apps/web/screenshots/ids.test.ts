import { describe, expect, it } from "vitest";
import { fixedIds } from "./ids";

const SAM = { id: "019b3a00-0000-7000-8000-000000000001", kind: "person", label: "Sam Rivera" };
const LISBON = { id: "019b3a00-0000-7000-8000-000000000002", kind: "place", label: "Lisbon" };

describe("the ids of the captures", () => {
  it("are the same on every database", () => {
    const one = fixedIds([SAM, LISBON]);
    const other = { ...SAM, id: "019b3b11-1111-7111-8111-111111111111" };
    expect(fixedIds([LISBON, other]).shown(other.id)).toBe(one.shown(SAM.id));
    expect(one.shown(SAM.id)).not.toBe(one.shown(LISBON.id));
  });

  it("go back to the ids the server knows, anywhere in a text", () => {
    const ids = fixedIds([SAM, LISBON]);
    const url = `/api/v1/memory/entities/${SAM.id}?near=${LISBON.id}`;
    expect(ids.shown(url)).not.toContain(SAM.id);
    expect(ids.real(ids.shown(url))).toBe(url);
  });

  it("leave any other id alone", () => {
    const id = "019b3a00-0000-7000-8000-000000000009";
    expect(fixedIds([SAM]).shown(id)).toBe(id);
  });

  it("tell two things of the same name apart, by age", () => {
    const second = { ...SAM, id: "019b3a00-0000-7000-8000-000000000003" };
    const ids = fixedIds([second, SAM]);
    expect(ids.shown(second.id)).not.toBe(ids.shown(SAM.id));
    expect(ids.shown(SAM.id)).toBe(fixedIds([SAM]).shown(SAM.id));
  });
});
