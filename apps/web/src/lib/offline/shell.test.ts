import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { FILES, filesOf, SHELL } from "./shell";

describe("the page kept by a device", () => {
  it("finds the files a page names, once each, whatever quotes them", () => {
    const page = `<link rel="stylesheet" href="/_next/static/chunks/a1.css"/>
      <script src="/_next/static/chunks/b2.js" async=""></script>
      <script>self.__next_f.push([1,"[\\"/_next/static/chunks/b2.js\\",\\"/_next/static/media/c3.woff2\\"]"])</script>`;
    expect(filesOf(page)).toEqual([
      "/_next/static/chunks/a1.css",
      "/_next/static/chunks/b2.js",
      "/_next/static/media/c3.woff2",
    ]);
  });

  it("is looked for by the service worker under the same names", () => {
    const worker = readFileSync(join(import.meta.dirname, "../../../public/sw.js"), "utf8");
    expect(worker).toContain(`const SHELL = "${SHELL}";`);
    expect(worker).toContain(`const FILES = "${FILES}";`);
  });
});
