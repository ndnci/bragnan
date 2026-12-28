import { describe, expect, it } from "vitest";
import en from "../../i18n/messages/en.json";
import {
  namesSites,
  ownChoices,
  readProxy,
  ruleOf,
  rulesOf,
  serviceOf,
  waysOutServices,
  waysOutUses,
} from "./waysOut";

describe("the address of a proxy", () => {
  it("is taken apart as services write it", () => {
    expect(readProxy(" socks5://ana:p%40ss@proxy.example:1080 ")).toEqual({
      kind: "socks5",
      host: "proxy.example",
      port: "1080",
      username: "ana",
      password: "p@ss",
    });
    expect(readProxy("http://proxy.example:8080")).toMatchObject({
      kind: "http",
      port: "8080",
      username: "",
    });
    expect(readProxy("p.webshare.example:80:name-fr-1:secret")).toEqual({
      host: "p.webshare.example",
      port: "80",
      username: "name-fr-1",
      password: "secret",
    });
    expect(readProxy("203.0.113.7:3128")).toMatchObject({ host: "203.0.113.7", port: "3128" });
  });

  it("stays as it is typed when it is only a name", () => {
    for (const s of ["", "proxy.example", "proxy", "http://", "a b:80"]) expect(readProxy(s)).toBeNull();
  });
});

describe("the services", () => {
  const texts: Record<string, unknown> = en.waysOut.services;

  it("have a name, a line and a cost that can be said", () => {
    for (const s of waysOutServices) {
      expect(s.name ?? (texts[s.id] as { name?: string } | undefined)?.name, s.id).toBeTruthy();
      if (s.own) expect((texts[s.id] as { about?: string }).about, s.id).toBeTruthy();
    }
    expect(serviceOf("home_router")?.kinds).toEqual(["wireguard"]);
  });

  it("start with the person's own connection, which is free", () => {
    const own = waysOutServices.filter((s) => s.own);
    expect(waysOutServices.slice(0, own.length)).toEqual(own);
    expect(own.every((s) => s.cost === "free")).toBe(true);
  });
});

describe("what goes through it", () => {
  const way = { uses: ["pages", "mail"], rule: "refused", own_rules: {} } as const;

  it("follows the choice made for all, or its own", () => {
    expect(ruleOf({ ...way }, "pages")).toBe("refused");
    // A mailbox does not say that it refuses an address.
    expect(ruleOf({ ...way }, "mail")).toBe("always");
    expect(ruleOf({ rule: "always", own_rules: { mail: "sites" } }, "mail")).toBe("sites");
  });

  it("asks for sites as soon as one of its uses needs them", () => {
    const uses: ["pages", "mail"] = ["pages", "mail"];
    expect(namesSites({ ...way, uses })).toBe(false);
    expect(namesSites({ uses, rule: "refused", own_rules: { mail: "sites" } })).toBe(true);
    // Of a use that is not chosen: nothing needs them.
    expect(namesSites({ uses, rule: "refused", own_rules: { models: "sites" } })).toBe(false);
    expect(ownChoices({ uses, rule: "refused", own_rules: { mail: "refused" } })).toBe(false);
    expect(ownChoices({ uses, rule: "refused", own_rules: { mail: "always" } })).toBe(true);
  });

  it("has a name, a line and at least two choices", () => {
    for (const u of waysOutUses) {
      expect(en.waysOut.use[u] && en.waysOut.useHint[u], u).toBeTruthy();
      expect(rulesOf(u).length, u).toBeGreaterThan(1);
    }
  });
});
