import { expect, test } from "vitest";
import { askedFields, isBlank, lacking } from "./tableForm";

const fields = [
  { key: "what", kind: "text", required: true },
  { key: "price", kind: "money" },
  { key: "paid", kind: "checkbox", required: true },
  { key: "total", kind: "formula" },
];
const keys = (chosen?: string[]) => askedFields(fields, chosen).map((f) => f.key);

test("a form asks for what was chosen, and for what the table requires", () => {
  expect(keys()).toEqual(["what", "price", "paid"]);
  expect(keys(["price"])).toEqual(["price", "what", "paid"]);
  // Only columns that are gone, or computed: all of them rather than none.
  expect(keys(["total", "gone"])).toEqual(["what", "price", "paid"]);
});

test("it says what is missing before the row is added", () => {
  expect(lacking(fields, { price: 3 }).map((f) => f.key)).toEqual(["what"]);
  expect(lacking(fields, { what: "Paint" })).toEqual([]);
  expect(isBlank({ what: null, tags: [] })).toBe(true);
  expect(isBlank({ price: 0 })).toBe(false);
});
