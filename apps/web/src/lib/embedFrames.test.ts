import { readFileSync } from "node:fs";
import { EMBED } from "@bragnan/client/embeds";
import { describe, expect, it } from "vitest";
import { embedFrame } from "./embedFrames";

describe("the pages that hold a site or code", () => {
  it("are three, and nothing else is", () => {
    for (const path of Object.values(EMBED)) expect(embedFrame(path, "n")).not.toBeNull();
    for (const path of ["/embed", "/embed/", "/embed/else", "/"]) expect(embedFrame(path, "n")).toBeNull();
  });

  it("hold code away from this Bragnan, and let nobody else show them", () => {
    for (const path of [EMBED.alone, EMBED.outside]) {
      const { csp } = embedFrame(path, "n")!;
      expect(csp).toMatch(/; sandbox allow-scripts/);
      expect(csp).not.toContain("allow-same-origin");
      expect(csp).toContain("frame-ancestors 'self'");
      expect(csp).toContain("object-src 'none'");
    }
    const alone = embedFrame(EMBED.alone, "n")!.csp;
    expect(alone).toContain("default-src 'none'");
    expect(alone).not.toMatch(/https?:|\*|'self'(?!$)/);
    // Not even over HTTP once it may reach other sites.
    expect(embedFrame(EMBED.outside, "n")!.csp).not.toMatch(/http:|\*/);
  });

  it("run only their own script around a site", () => {
    const { html, csp } = embedFrame(EMBED.site, "abc")!;
    expect(csp).toContain("script-src 'nonce-abc';");
    expect(csp).toContain("frame-ancestors 'self'");
    expect(html.match(/<script nonce="abc">/g)).toHaveLength(1);
    expect(html).not.toContain("allow-top-navigation");
  });

  it("keep their own headers: those of the app would refuse to show them", () => {
    const config = readFileSync(new URL("../../next.config.ts", import.meta.url), "utf8");
    const source = /source: "(\/\(\(\?![^"]+)", headers: securityHeaders/.exec(config)?.[1];
    const applies = new RegExp(`^${source!.replaceAll("\\\\", "\\")}$`);
    for (const path of Object.values(EMBED)) expect(applies.test(path)).toBe(false);
    for (const path of ["/", "/pages", "/embedded", "/embed/else"]) expect(applies.test(path)).toBe(true);
  });
});
