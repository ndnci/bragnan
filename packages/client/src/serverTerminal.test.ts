import { describe, expect, it, test } from "vitest";
import { bytesOf, endOf, installerOf, keyOf, readPage, typedPath, Typing, withCtrl } from "./serverTerminal";

const soon = (ms = 5) => new Promise((done) => setTimeout(done, ms));

test("what is typed meanwhile goes together, in its order", async () => {
  const sent: string[] = [];
  let answer = () => {};
  const typing = new Typing(
    (text) => {
      sent.push(text);
      return new Promise<void>((done) => (answer = done));
    },
    () => {},
    0,
  );
  typing.type("l");
  typing.type("s");
  typing.type("\r");
  expect(sent).toEqual(["l"]);
  answer();
  await soon();
  expect(sent).toEqual(["l", "s\r"]);
});

test("what did not arrive is said, and never sent again", async () => {
  const sent: string[] = [];
  const lost: unknown[] = [];
  const typing = new Typing(
    (text) => {
      sent.push(text);
      return sent.length === 1 ? Promise.reject(new Error("away")) : Promise.resolve();
    },
    (e) => lost.push(e),
    0,
  );
  typing.type("reboot");
  typing.type("\r");
  await soon();
  expect(lost).toHaveLength(1);
  typing.type("ls");
  await soon();
  expect(sent).toEqual(["reboot", "ls"]);
});

test("a long paste is sent in pieces that cut no character", async () => {
  const sent: string[] = [];
  const typing = new Typing(
    (text) => {
      sent.push(text);
      return Promise.resolve();
    },
    () => {},
    0,
  );
  const long = "a" + "😀".repeat(20_000);
  typing.type(long);
  await soon(50);
  expect(sent.length).toBeGreaterThan(1);
  expect(sent.join("")).toBe(long);
  // A half of a character cannot be written as UTF-8.
  for (const piece of sent) expect(() => encodeURIComponent(piece)).not.toThrow();
});

test("Ctrl changes a letter, and nothing else", () => {
  expect(withCtrl("c")).toBe("\x03");
  expect(withCtrl("[")).toBe("\x1b");
  expect(withCtrl("1")).toBe("1");
  expect(withCtrl("ls")).toBe("ls");
});

test("the bytes are those that were sent", () => {
  expect([...bytesOf("w6k=")]).toEqual([0xc3, 0xa9]);
});

test("an end that this version does not know is a plain end", () => {
  expect(endOf("too_long")).toBe("too_long");
  expect(endOf("something_new")).toBe("closed");
});

test("an editor gets the arrows it asked for", () => {
  expect(keyOf("up", false)).toBe("\x1b[A");
  expect(keyOf("up", true)).toBe("\x1bOA");
  expect(keyOf("esc", true)).toBe("\x1b");
});

test("only what the page of the phone says is read", () => {
  expect(readPage('{"kind":"typed","text":"ls"}')).toEqual({ kind: "typed", text: "ls" });
  expect(readPage('{"kind":"size","cols":40,"rows":20}')).toEqual({ kind: "size", cols: 40, rows: 20 });
  expect(readPage('{"kind":"size","cols":"40"}')).toBeNull();
  expect(readPage("null")).toBeNull();
  expect(readPage("{")).toBeNull();
});

test("the command works from any folder, whatever its name", () => {
  expect(installerOf(null)).toBe("./install.sh");
  expect(installerOf({ folder: "/opt/bragnan", folder_of_root: true })).toBe("sudo /opt/bragnan/install.sh");
  expect(installerOf({ folder: "/home/ada/my bragnan", folder_of_root: false })).toBe(
    "'/home/ada/my bragnan/install.sh'",
  );
});

describe("the path of a file that was sent", () => {
  it("is one word of a command, whatever its name", () => {
    expect(typedPath("/opt/bragnan/photo.png")).toBe("/opt/bragnan/photo.png ");
    expect(typedPath("/root/it's $(here).txt")).toBe("'/root/it'\\''s $(here).txt' ");
  });
  it("is not typed when a terminal would take it for something else", () => {
    expect(typedPath("/tmp/a\nreboot\n/b")).toBeNull();
    expect(typedPath("/tmp/\u001b[201~x")).toBeNull();
    expect(typedPath("/tmp/\u202egnp.exe")).toBeNull();
  });
});
