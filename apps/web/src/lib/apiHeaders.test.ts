import { expect, it } from "vitest";
import { asksForVault, fieldOf, headerRows, headersToSend } from "./apiHeaders";

const ITEM = "0192f0c1-2222-7000-8000-000000000001";

it("opens the vault for an @ that begins a word", () => {
  expect(["@", "Token @"].every(asksForVault)).toBe(true);
  expect(["", "me@", "me@example.com", "@ ", "2"].some(asksForVault)).toBe(false);
});

it("sends the item of the vault and never writes it as a value", () => {
  const rows = [
    { name: " X-Version ", value: " 2 ", item: null },
    { name: "X-App-Key", value: "Token ", item: ITEM },
    { name: "", value: "left empty", item: null },
  ];
  const sent = headersToSend(rows);
  expect(sent).toEqual({
    headers: { "X-Version": "2" },
    secret_headers: { "X-App-Key": { item: ITEM, before: "Token " } },
  });
  expect(headerRows({ headers: sent.headers!, secret_headers: sent.secret_headers! })).toEqual([
    { name: "X-Version", value: "2", item: null },
    { name: "X-App-Key", value: "Token ", item: ITEM },
  ]);
});

it("names the field of an item that has several", () => {
  const rows = [{ name: "X-Client-Secret", value: "", item: fieldOf(ITEM, "b2") }];
  const sent = headersToSend(rows);
  expect(sent.secret_headers).toEqual({ "X-Client-Secret": { item: ITEM, field: "b2", before: "" } });
  expect(headerRows({ headers: {}, secret_headers: sent.secret_headers! })).toEqual(rows);
});
