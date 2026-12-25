// @ts-check
import { describe, expect, it } from "vitest";
import { personCheck, restOf } from "../src/rules.mjs";

/** @param {Partial<Parameters<typeof personCheck>[0]>} seen */
const seen = (seen) =>
  personCheck({
    status: 200,
    headers: {},
    url: "https://shop.example/",
    page: "",
    frames: [],
    answered: false,
    ...seen,
  });

describe("a page that asks for a person", () => {
  it("is told by what only such a page has", () => {
    expect(seen({ status: 403, headers: { "cf-mitigated": "challenge", "cf-ray": "1" } })).toEqual({
      by: "cloudflare",
      whole: true,
    });
    expect(seen({ status: 202, headers: { "x-amzn-waf-action": "challenge" } })).toEqual({
      by: "aws",
      whole: true,
    });
    expect(seen({ url: "https://www.google.com/sorry/index?continue=x", status: 429 })?.by).toBe("google");
    expect(seen({ status: 403, page: '<script src="https://ct.captcha-delivery.com/c.js">' })?.by).toBe(
      "datadome",
    );
    expect(seen({ status: 403, page: '<div id="px-captcha">' })?.by).toBe("human");
    expect(seen({ status: 403, page: "Incapsula incident ID: 1" })?.by).toBe("imperva");
  });

  it("is not a page that is refused, or that speaks of it", () => {
    expect(seen({ status: 403, headers: { "cf-ray": "1" } })).toBeNull();
    expect(seen({ status: 429 })).toBeNull();
    expect(seen({ page: "How px-captcha works" })).toBeNull();
  });

  it("may only have a box in it, until it is ticked", () => {
    const box = "https://www.google.com/recaptcha/api2/anchor?ar=1&k=x&size=normal&cb=y";
    expect(seen({ frames: [box] })).toEqual({ by: "recaptcha", whole: false });
    expect(seen({ frames: [box], answered: true })).toBeNull();
    // The kind nobody sees asks nothing.
    expect(seen({ frames: [box.replace("normal", "invisible")] })).toBeNull();
    expect(seen({ frames: ["https://newassets.hcaptcha.com/captcha/v1/a/static/hcaptcha.html"] })?.by).toBe(
      "hcaptcha",
    );
    expect(seen({ frames: ["https://challenges.cloudflare.com/cdn-cgi/challenge-platform/x"] })?.whole).toBe(
      false,
    );
    expect(seen({ frames: ["https://hcaptcha.com.evil.example/"] })).toBeNull();
  });
});

it("a site that is asked too much is left alone as long as it says, within reason", () => {
  const now = Date.parse("2027-01-01T00:00:00Z");
  expect(restOf("120", now)).toBe(120);
  expect(restOf("Fri, 01 Jan 2027 00:02:00 GMT", now)).toBe(120);
  expect(restOf("86400", now)).toBe(1800);
  for (const none of [undefined, "", "soon", "0", "Thu, 31 Dec 2026 00:00:00 GMT"])
    expect(restOf(none, now)).toBe(60);
});
