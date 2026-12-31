import { describe, expect, it } from "vitest";
import { OUTSIDE_CHECKS } from "./robotCheck";
import { checkFrame } from "./robotCheckFrame";

const page = (q: Record<string, string>) => checkFrame(new URLSearchParams(q), "n0nce");

describe("the frame of the check of an outside service", () => {
  it.each(OUTSIDE_CHECKS)("lets %s in, and nothing else", (service) => {
    const made = page({ service, key: "0x4AAA-key_1", lang: "fr", dark: "1" })!;
    expect(made.html).toContain('"0x4AAA-key_1"');
    expect(made.csp).toContain("default-src 'none'");
    expect(made.csp).toContain("frame-ancestors 'self'");
    expect(made.csp).not.toContain("https: ");
    // Every script of the page carries the nonce.
    expect(made.html.match(/<script /g)).toHaveLength(made.html.match(/<script nonce="n0nce"/g)!.length);
  });

  it("refuses a service it does not know, and a key that is not one", () => {
    expect(page({ service: "other", key: "abcd" })).toBeNull();
    expect(page({ service: "turnstile", key: "" })).toBeNull();
    expect(page({ service: "turnstile", key: '"</script><script>' })).toBeNull();
  });

  it("falls back on English for a language that is not a code", () => {
    expect(page({ service: "turnstile", key: "abcd", lang: '"><b>' })!.html).toContain('<html lang="en">');
  });
});
