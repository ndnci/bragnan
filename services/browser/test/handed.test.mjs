// @ts-check
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Handed, KEPT_FREE, MAX_HANDED } from "../src/handed.mjs";

const A = "a".repeat(32);
const B = "b".repeat(32);
const part = (/** @type {string} */ text) => Buffer.from(text).toString("base64");
const roomy = async () => MAX_HANDED * 100;

describe("files a person gives to a page (ADR-0242)", () => {
  /** @type {string} */ let dir;
  beforeEach(async () => {
    dir = await mkdtemp(join(tmpdir(), "bragnan-handed-"));
  });
  afterEach(() => rm(dir, { recursive: true, force: true }));

  it("writes the parts of a file in order, under its name", async () => {
    const files = new Handed(dir, roomy);
    expect(
      await files.add({ ref: A, seq: 0, name: "../Holiday film.mp4", size: 6, data: part("abc") }),
    ).toEqual({
      whole: false,
    });
    expect(() => files.paths([A])).toThrow(/whole/);
    expect(await files.add({ ref: A, seq: 1, data: part("def") })).toEqual({ whole: true });
    const [path = ""] = files.paths([A]);
    expect(basename(path)).toBe("Holiday film.mp4");
    expect(await readFile(path, "utf8")).toBe("abcdef");
  });

  it("keeps two files of the same name apart", async () => {
    const files = new Handed(dir, roomy);
    await files.add({ ref: A, seq: 0, name: "a.png", size: 1, data: part("1") });
    await files.add({ ref: B, seq: 0, name: "a.png", size: 1, data: part("2") });
    expect(new Set(files.paths([A, B])).size).toBe(2);
  });

  it("leaves nothing of a file that came wrong", async () => {
    const files = new Handed(dir, roomy);
    await expect(files.add({ ref: A, seq: 1, data: part("x") })).rejects.toThrow(/order/);
    await files.add({ ref: A, seq: 0, name: "a", size: 3, data: part("ab") });
    await expect(files.add({ ref: A, seq: 1, data: part("cde") })).rejects.toThrow(/larger/);
    await expect(files.add({ ref: "../up", seq: 0, name: "a", size: 1, data: part("a") })).rejects.toThrow();
    await expect(files.add({ ref: A, seq: 0, name: "a", size: 0, data: "" })).rejects.toThrow(/empty/);
    expect(files.size).toBe(0);
    expect(await readdir(dir)).toEqual([]);
  });

  it("stops at what one browser may hold, and before the disk is full", async () => {
    const files = new Handed(dir, roomy);
    await files.add({ ref: A, seq: 0, name: "a", size: MAX_HANDED, data: part("a") });
    await expect(files.add({ ref: B, seq: 0, name: "b", size: 1, data: part("b") })).rejects.toThrow(
      /at most/,
    );
    const full = new Handed(dir, async () => KEPT_FREE);
    await expect(full.add({ ref: B, seq: 0, name: "b", size: 1, data: part("b") })).rejects.toThrow(/room/);
  });
});
