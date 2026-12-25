import { ed25519 } from "@noble/curves/ed25519.js";
import { describe, expect, it } from "vitest";
import contract from "../../../../contracts/browser-orders.json";
import { covers, decide, HOLDS, readOrder, siteOf, type Order, type Site, type What } from "./orders";

const secret = new Uint8Array(32).fill(7);
const encoded = (b: Uint8Array) =>
  btoa(String.fromCharCode(...b))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
const known = { key: encoded(ed25519.getPublicKey(secret)), computer: "me", last: 10 };
const now = Date.parse("2026-12-25T12:00:00Z");
const order = (change: Record<string, unknown> = {}): Record<string, unknown> => ({
  protocol: "bragnan-computer/1",
  computer: "me",
  number: 11,
  ends: "2026-12-25T12:02:00Z",
  approved: false,
  request: "r",
  outside: false,
  what: { do: "tabs" },
  ...change,
});
const signed = (o: unknown, by = secret) => {
  const document = JSON.stringify(o);
  return { document, signature: encoded(ed25519.sign(new TextEncoder().encode(document), by)), number: 11 };
};
const read = (o: unknown, by?: typeof secret) => readOrder(signed(o, by), known, now);

describe("an order", () => {
  it("is followed when the instance signed it, for this browser, now, for the first time", async () => {
    expect(await read(order())).toMatchObject({ number: 11, what: { do: "tabs" } });
    expect(await read(order(), new Uint8Array(32).fill(8))).toBe("signature");
    expect(await readOrder({ ...signed(order()), signature: "?" }, known, now)).toBe("signature");
    expect(await read(order({ computer: "another" }))).toBe("other_computer");
    expect(await read(order({ number: 10 }))).toBe("again");
    expect(await read(order({ ends: "2026-12-25T11:59:59Z" }))).toBe("ended");
    expect(await read(order({ ends: "2026-12-25T13:00:00Z" }))).toBe("ended");
    expect(await read(order({ protocol: "bragnan-pairing/1" }))).toBe("unknown");
  });

  it("is refused when it says anything that is not understood whole", async () => {
    const use = (act: unknown) => ({ do: "use", site: "a.test", tab: 1, act });
    const press = { act: "press", item: 1, name: "Send" };
    expect(await read(order({ what: use(press) }))).toMatchObject({ what: use(press) });
    for (const what of [
      { do: "constructor" },
      { do: "look" },
      { do: "run", program: "/bin/sh", folder: "/" },
      { do: "open", address: "javascript:alert(1)" },
      { do: "page", site: "A.test", tab: 1 },
      { do: "page", site: "a.test", tab: -1 },
      use({ act: "constructor" }),
      use({ act: "toString" }),
      use({ ...press, name: "Send\nmoney" }),
      use({ ...press, more: true }),
      use({ act: "fill", item: 1, name: "a", text: "x".repeat(5001) }),
      use({ act: "fill", item: 1, name: "a", text: "a\tb" }),
      use({ act: "choose", item: 1, name: "a", choice: "" }),
      null,
    ]) {
      expect(await read(order({ what })), JSON.stringify(what)).toBe("unknown");
    }
    expect(await read(order({ also: 1 }))).toBe("unknown");
  });
});

describe("the sites chosen here", () => {
  it("are found in an address as the instance finds them", () => {
    for (const { address, site } of contract.sites) expect(siteOf(address), address).toBe(site);
  });

  it("say of an order what the instance expects", () => {
    for (const c of contract.decisions) {
      const asked = { what: c.what as What, approved: c.approved ?? false, outside: c.outside ?? false };
      expect(decide(contract.allowed as Site[], asked), JSON.stringify(c)).toBe(c.decision);
    }
    expect(decide([], { what: { do: "tabs" }, approved: true, outside: false })).toBe("refused");
  });

  it("hold a yes for the same request and the same site, and never for more", () => {
    const open: What = { do: "open", address: "https://www.a.test/x" };
    const page = (site: string): What => ({ do: "page", site, tab: 1 });
    const use = (site: string): What => ({ do: "use", site, tab: 1, act: { act: "back" } });
    const yes = (what: What) => ({ request: "r", what, until: now + HOLDS });
    const asked = (what: What, request = "r"): Pick<Order, "what" | "request"> => ({ what, request });
    expect(covers(yes(use("a.test")), asked(open), now)).toBe(true);
    expect(covers(yes(open), asked(page("a.test")), now)).toBe(true);
    expect(covers(yes(open), asked(use("a.test")), now)).toBe(false);
    expect(covers(yes(page("a.test")), asked(open), now)).toBe(false);
    expect(covers(yes(use("a.test")), asked(use("b.test")), now)).toBe(false);
    expect(covers(yes(use("a.test")), asked(use("a.test"), "other"), now)).toBe(false);
    expect(covers(yes(use("a.test")), asked(use("a.test")), now + HOLDS)).toBe(false);
    expect(covers(yes({ do: "tabs" }), asked({ do: "tabs" }), now)).toBe(false);
  });
});
