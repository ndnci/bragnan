// @ts-check
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { contextOf, engineOf, launcherOf, lightpandaArguments } from "../src/engine.mjs";
import { addressOf, headFor, hostOf } from "../src/own.mjs";
import { isInside, keptFrom, refusedInClear, siteLists, versionOf } from "../src/rules.mjs";

/** @type {{ engines: { id: string, browser: string, draws: boolean, camouflage?: boolean }[] }} */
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

  it("hides that it is driven only when that was asked for, and only where it can", () => {
    const p = { proxy: undefined, locale: "fr-FR", timezone: "Europe/Paris" };
    for (const e of list.engines) {
      const usual = launcherOf(engineOf(e.id), p);
      expect(launcherOf(engineOf(e.id), { ...p, camouflage: false }), e.id).toBe(usual);
      expect(launcherOf(engineOf(e.id), { ...p, camouflage: true }) !== usual, e.id).toBe(!!e.camouflage);
    }
  });

  it("is the same Chromium whatever drives it", () => {
    const of = (/** @type {string} */ name) => {
      const at = new URL(`../node_modules/${name}/browsers.json`, import.meta.url);
      /** @type {{ browsers: { name: string, revision: string }[] }} */
      const all = JSON.parse(readFileSync(at, "utf8"));
      return all.browsers.find((b) => b.name === "chromium")?.revision;
    };
    expect(of("patchright-core")).toBeDefined();
    expect(of("patchright-core")).toBe(of("playwright-core"));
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

describe("somebody's own browser", () => {
  it("is where its address says, by the name it answers to", () => {
    const host = (/** @type {string} */ a) => hostOf(addressOf(a));
    expect(addressOf("wss://b.example.org/x?token=1")).toEqual({
      host: "b.example.org",
      port: 443,
      tls: true,
      http: false,
      path: "/x?token=1",
    });
    expect(host("wss://b.example.org/x")).toBe("b.example.org:443");
    expect(host("http://192.168.1.20:9222")).toBe("192.168.1.20:9222");
    expect(host("ws://[fd00::2]:9222")).toBe("[fd00::2]:9222");
    // Chrome refuses every other name.
    expect(host("http://my-computer:9222")).toBe("localhost:9222");
    expect(() => addressOf("ftp://b.example.org")).toThrow();
    expect(() => addressOf(undefined)).toThrow();
    const head = "GET /x HTTP/1.1\r\nHost: 127.0.0.1:4000\r\nUpgrade: websocket\r\n\r\n";
    expect(headFor(head, addressOf("wss://b.example.org/x"))).toBe(
      head.replace("127.0.0.1:4000", "b.example.org:443"),
    );
  });

  it("does not visit the network it stands in", () => {
    for (const ip of [
      "127.0.0.1",
      "10.1.2.3",
      "172.20.0.1",
      "192.168.1.1",
      "169.254.169.254",
      "100.64.0.1",
      "0.0.0.0",
    ])
      expect(isInside(ip), ip).toBe(true);
    for (const ip of ["::1", "fd00::1", "fe80::1", "::ffff:192.168.1.1"]) expect(isInside(ip), ip).toBe(true);
    for (const ip of ["93.184.215.14", "172.66.0.1", "2606:4700::1"]) expect(isInside(ip), ip).toBe(false);
    const all = siteLists("*");
    for (const url of [
      "http://localhost:3000/",
      "http://nas/",
      "http://box.lan/",
      "http://[::1]/",
      "http://0x7f.1/",
    ])
      expect(keptFrom(url, all), url).toBe("private_network");
  });

  it("says when Chrome itself refuses a page without encryption", () => {
    const said = "page.goto: net::ERR_BLOCKED_BY_CLIENT at http://example.org/";
    expect(refusedInClear("http://example.org/", said)).toBe(true);
    expect(refusedInClear("https://example.org/", said)).toBe(false);
    expect(refusedInClear("http://example.org/", "net::ERR_NAME_NOT_RESOLVED")).toBe(false);
  });

  it("keeps to the sites that every list allows", () => {
    expect(keptFrom("https://example.org/", siteLists("*"))).toBeNull();
    const lists = siteLists("*|example.org,*.shop.example");
    expect(keptFrom("https://example.org./", lists)).toBeNull();
    expect(keptFrom("https://a.shop.example/", lists)).toBeNull();
    expect(keptFrom("https://shop.example/", lists)).toBe("site_not_allowed");
    expect(keptFrom("https://notexample.org/", lists)).toBe("site_not_allowed");
    // Nothing said is nothing allowed.
    expect(keptFrom("https://example.org/", siteLists(undefined))).toBe("site_not_allowed");
  });
});
