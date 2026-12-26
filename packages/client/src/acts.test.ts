import { expect, test } from "vitest";
import { actOf, inSite } from "./acts";

// The lines that crates/computer/src/order.rs writes; its tests hold the same ones.
test("a line of an act is read again", () => {
  expect(actOf('press "Send"')).toEqual({ kind: "press", name: "Send" });
  expect(actOf(String.raw`press "Say \"yes\" \\ no"`)).toEqual({
    kind: "press",
    name: String.raw`Say "yes" \ no`,
  });
  expect(actOf('click "Amount" at 300,330')).toEqual({ kind: "click", name: "Amount" });
  expect(actOf('write 8 characters in "Amount"')).toEqual({ kind: "fill", name: "Amount" });
  expect(actOf("write 1950 characters")).toEqual({ kind: "type" });
  expect(actOf("keys ctrl+s")).toEqual({ kind: "keys", keys: "ctrl+s" });
  expect(actOf("scroll down")).toEqual({ kind: "down" });
  expect(actOf("scroll up")).toEqual({ kind: "up" });
});

test("anything else is left as it is", () => {
  for (const line of ["", "/home/ada/notes.txt", "press Send", "scroll left"]) expect(actOf(line)).toBeNull();
});

test("what was done in a page is read again", () => {
  expect(actOf('write 3 characters in "Search", then Enter')).toEqual({ kind: "fill", name: "Search" });
  expect(actOf(String.raw`choose "A \"b\"" in "Size"`)).toEqual({
    kind: "choose",
    choice: 'A "b"',
    name: "Size",
  });
  expect(actOf("go back")).toEqual({ kind: "back" });
  expect(inSite('127.0.0.1:4173: press "a: b"')).toEqual({ site: "127.0.0.1:4173", rest: 'press "a: b"' });
  expect(inSite("shop.test")).toEqual({ site: "shop.test", rest: "" });
});
