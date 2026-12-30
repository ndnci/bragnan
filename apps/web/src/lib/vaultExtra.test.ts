import { expect, test } from "vitest";
import { extraRows, extraToSend, sameExtra, writtenRows } from "./vaultExtra";

const names = [
  { id: "a1", label: "Client ID" },
  { id: "b2", label: "Client secret" },
];

test("a field that is renamed keeps its value, and an empty line is not a field", () => {
  const rows = extraRows(names);
  expect(sameExtra(rows, names)).toBe(true);
  const changed = [
    { ...rows[1]!, label: "Secret" },
    { key: "n", kept: false, label: "", value: " " },
    { key: "m", kept: false, label: "Tenant", value: "t-1" },
  ];
  expect(sameExtra(changed, names)).toBe(false);
  expect(extraToSend(writtenRows(changed))).toEqual([
    { id: "b2", label: "Secret", value: undefined },
    { id: undefined, label: "Tenant", value: "t-1" },
  ]);
});

test("a new value or another order is a change", () => {
  const rows = extraRows(names);
  expect(sameExtra([rows[1]!, rows[0]!], names)).toBe(false);
  expect(sameExtra([rows[0]!, { ...rows[1]!, value: "new" }], names)).toBe(false);
  expect(sameExtra([rows[0]!], names)).toBe(false);
});
