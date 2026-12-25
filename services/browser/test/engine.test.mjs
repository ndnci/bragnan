// @ts-check
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { contextOf, engineOf, lightpandaArguments } from "../src/engine.mjs";
import { versionOf } from "../src/rules.mjs";

/** @type {{ engines: { id: string, browser: string, draws: boolean }[] }} */
const list = JSON.parse(
  readFileSync(new URL("../../../contracts/browser-engines.json", import.meta.url), "utf8"),
);

describe("the browser of the image", () => {
  it("knows every browser of the list, and draws what the list says", () => {
    for (const e of list.engines) expect(engineOf(e.id).draws, e.id).toBe(e.draws);
  });

  it("is the complete one unless the image says otherwise, and refuses another name", () => {
    expect(engineOf(undefined).id).toBe("full");
    expect(engineOf("").id).toBe("full");
    expect(() => engineOf("netscape")).toThrow();
  });

  it("tells a page the size of the screen only when there is one", () => {
    expect(contextOf(engineOf("full"), "fr-FR").screen).toBeDefined();
    expect(contextOf(engineOf("light"), "fr-FR").screen).toBeUndefined();
    expect(contextOf(engineOf("light"), "fr-FR").locale).toBe("fr-FR");
  });

  it("starts Lightpanda for itself only, through the filter of the sandbox", () => {
    const p = { proxy: "http://10.0.0.1:3128", locale: "fr-FR", timezone: "Europe/Paris" };
    const all = lightpandaArguments(9222, p);
    const after = (/** @type {string} */ name) => all[all.indexOf(name) + 1];
    expect(after("--host")).toBe("127.0.0.1");
    expect(after("--http-proxy")).toBe(p.proxy);
    expect(after("--timezone")).toBe("Europe/Paris");
    expect(all).toContain("--disable-metrics");
    expect(lightpandaArguments(9222, { ...p, proxy: undefined })).not.toContain("--http-proxy");
  });
});
