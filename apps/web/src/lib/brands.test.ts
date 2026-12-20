import en from "@bragnan/i18n/messages/en.json";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { assistantBrands, browserBrand, cardBrands, providerBrands, UNBRANDED_PROVIDERS } from "./brands";
import { findProvider } from "./mailProviders";
import { mailServers } from "./mailServers";

describe("the logos of services", () => {
  it("cover every model provider Bragnan knows, or say it has none", () => {
    const rust = readFileSync(
      new URL("../../../../crates/providers/src/catalog.rs", import.meta.url),
      "utf8",
    );
    const body = /pub enum ProviderKind \{([\s\S]*?)\n\}/.exec(rust)![1]!;
    const kinds = [...body.matchAll(/^ {4}([A-Z]\w*),/gm)].map((m) =>
      m[1]!.replace(/(?!^)([A-Z])/g, "_$1").toLowerCase(),
    );
    expect(kinds.length).toBeGreaterThan(20);
    expect([...Object.keys(providerBrands), ...UNBRANDED_PROVIDERS].sort()).toEqual(kinds.sort());
  });

  it("cover every payment network and every assistant an import comes from", () => {
    const networks = Object.keys(en.vault.brands).filter((b) => b !== "card");
    expect(Object.keys(cardBrands).sort()).toEqual(networks.sort());
    expect(Object.keys(assistantBrands).sort()).toEqual(Object.keys(en.agentImports.platforms).sort());
  });

  it("cover the outgoing email services, with a tile of their own or a letter", () => {
    for (const id of Object.keys(mailServers)) {
      const logo = findProvider(id) ? findProvider(id)!.logo : id;
      if (logo)
        expect(
          () => readFileSync(new URL(`../../public/mail-providers/${logo}.svg`, import.meta.url)),
          id,
        ).not.toThrow();
    }
  });

  it("tell a browser from its name or its user agent", () => {
    const chrome =
      "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36";
    expect(browserBrand("Firefox on Linux")).toBe("firefox");
    expect(browserBrand(chrome)).toBe("chrome");
    expect(browserBrand(`${chrome} Edg/140.0`)).toBe("edge");
    expect(browserBrand(`${chrome} OPR/120.0`)).toBeNull();
    expect(browserBrand("Mozilla/5.0 (Macintosh) AppleWebKit/605.1 Version/18.0 Safari/605.1")).toBe(
      "safari",
    );
    expect(browserBrand("Browser on Linux")).toBeNull();
    expect(browserBrand(null)).toBeNull();
  });
});
