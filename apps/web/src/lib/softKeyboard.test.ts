// @vitest-environment jsdom
import { expect, it } from "vitest";
import { change, isAndroid, softKeyboard } from "./softKeyboard";

/** A field in a terminal, and what a keyboard does to it. */
function terminal() {
  const around = document.createElement("div");
  const field = document.createElement("textarea");
  around.append(field);
  const [sent, engine]: [string[], string[]] = [[], []];
  for (const name of ["keydown", "input", "compositionend"])
    field.addEventListener(name, () => engine.push(name));
  const stop = softKeyboard(field, (text) => sent.push(text));
  field.dispatchEvent(new Event("focusin", { bubbles: true }));
  const write = (value: string) => {
    field.dispatchEvent(new Event("beforeinput", { bubbles: true }));
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const key = (code: number, name = "keydown") => {
    const e = new Event(name, { bubbles: true });
    Object.defineProperty(e, "keyCode", { value: code });
    field.dispatchEvent(e);
  };
  return { field, sent, engine, stop, write, key };
}

it("says what changed, a word made longer, corrected or deleted", () => {
  expect(change("l", "ls")).toBe("s");
  expect(change("teh", "the ")).toBe("\x7f\x7fhe ");
  expect(change("ls", "l")).toBe("\x7f");
  expect(change("a👍", "a")).toBe("\x7f");
  expect(change("ls", "ls\n")).toBe("\r");
  expect(change("ls", "ls")).toBe("");
});

it("sends each letter at once, and Enter as a terminal expects it", () => {
  const { field, sent, write } = terminal();
  write(`${field.value}l`);
  write(`${field.value}s`);
  write(`${field.value}\n`);
  write(`${field.value}y`);
  expect(sent).toEqual(["l", "s", "\r", "y"]);
});

it("deletes what was not typed in the field, as often as asked", () => {
  const { field, sent, write } = terminal();
  for (let i = 0; i < 5; i++) write(field.value.slice(0, -1));
  expect(sent).toEqual(Array(5).fill("\x7f"));
});

it("leaves real keys to the engine, and nothing of what the keyboard writes, so that nothing is sent twice", () => {
  const { field, engine, stop, write, key } = terminal();
  key(229);
  write(`${field.value}l`);
  field.dispatchEvent(new Event("compositionend", { bubbles: true }));
  expect(engine).toEqual([]);
  key(13);
  expect(engine).toEqual(["keydown"]);
  stop();
  key(229);
  expect(engine).toEqual(["keydown", "keydown"]);
});

it("does not send a second time what a real keyboard writes, and goes on with the one on the screen", () => {
  const { field, sent, write, key } = terminal();
  key(76);
  write(`${field.value}l`);
  expect(sent).toEqual([]);
  field.value = "";
  key(76, "keyup");
  key(229);
  write(field.value.slice(0, -1));
  expect(sent).toEqual(["\x7f"]);
});

it("is for Android alone", () => {
  expect(isAndroid("Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36")).toBe(true);
  expect(isAndroid("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X)")).toBe(false);
});
