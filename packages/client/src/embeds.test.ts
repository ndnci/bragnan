import { describe, expect, it } from "vitest";
import { documentOf, frameAddress, isWhole, namesSites, onlyFrame, policyOf, sandboxOf } from "./embeds";

describe("the code somebody pasted", () => {
  it("reaches nothing by itself, and only other sites once a person said so", () => {
    expect(policyOf(false)).not.toMatch(/https?:|wss?:|\*/);
    expect(policyOf(false)).toMatch(/^default-src 'none'/);
    expect(policyOf(true)).not.toMatch(/'self'|http:|\*/);
  });

  it("is never at home here", () => {
    for (const outside of [false, true]) expect(sandboxOf(outside)).not.toMatch(/same-origin|top-navigation/);
    expect(sandboxOf(false)).not.toContain("popups");
  });

  it("has its policy before anything of its own", () => {
    const policy = policyOf(false);
    for (const code of ["<p>Hi</p>", "<!DOCTYPE html><html><head><script>1</script></head></html>"]) {
      const page = documentOf(code, { dark: false, policy });
      expect(page.indexOf(policy)).toBeGreaterThan(0);
      expect(page.indexOf(policy)).toBeLessThan(page.search(/<p>|<html>/));
      expect(page.match(/<!doctype/gi)).toHaveLength(1);
    }
  });

  it("has the colours of the page when it is a few lines", () => {
    expect(documentOf("<b>1</b>", { dark: true })).toContain("color-scheme:dark");
    expect(documentOf("<html><b>1</b></html>", { dark: true })).not.toContain("color-scheme");
    expect(isWhole("<!-- mine -->\n<!doctype html><p>")).toBe(true);
    expect(isWhole("<header>1</header>")).toBe(false);
  });

  it("says whether it names other sites", () => {
    expect(namesSites('<script src="https://cdn.example.com/a.js"></script>')).toBe(true);
    expect(namesSites('<img src="//img.example.com/a.png">')).toBe(true);
    expect(namesSites('<svg xmlns="http://www.w3.org/2000/svg"></svg> // a word')).toBe(false);
  });
});

describe("the address of a site", () => {
  it("is taken from the code the site gives", () => {
    const code =
      '<iframe width="425" src="https://maps.example.com/embed?a=1&amp;b=2" allowfullscreen></iframe>';
    expect(frameAddress(code)).toBe("https://maps.example.com/embed?a=1&b=2");
    expect(onlyFrame(code)).toBe("https://maps.example.com/embed?a=1&b=2");
    expect(onlyFrame(`<h1>Map</h1>${code}`)).toBeNull();
    expect(frameAddress("<iframe src='//maps.example.com/x'></iframe>")).toBe("https://maps.example.com/x");
  });

  it("is completed, and is one of the web", () => {
    expect(frameAddress("status.example.com")).toBe("https://status.example.com/");
    expect(frameAddress('<iframe src="javascript:alert(1)"></iframe>')).toBeNull();
    expect(frameAddress("data:text/html,1")).toBeNull();
  });
});
