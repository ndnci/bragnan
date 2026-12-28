/**
 * What a way out to the internet can be made from (ADR-0137), and the address of a proxy as people paste it:
 * the web and the phone show the same list, which the server knows too (`contracts/ways-out.json`).
 */
import type { Schemas } from "@bragnan/sdk";
import contract from "../../../contracts/ways-out.json";

type WayOut = Schemas["WayOut"];

export type WayOutService = {
  id: string;
  /** A brand, the same in every language; the catalogs name the others. */
  name?: string;
  kinds: WayOut["kind"][];
  cost?: "free" | "limits" | "paid";
  /** The person's own connection. */
  own?: boolean;
  guides: { name?: string; url: string }[];
};

export const waysOutServices = contract.services as WayOutService[];

export const serviceOf = (id: string): WayOutService | undefined => waysOutServices.find((s) => s.id === id);

/** The kinds a program with a tunnel serves, in a part of the server that is installed apart. */
export const needsTunnel = (kind: WayOut["kind"]) => kind === "wireguard" || kind === "tailscale";

type Use = WayOut["uses"][number];
type Rule = WayOut["rule"];

/** What can go through one, in the order it is shown. */
export const waysOutUses = [
  "pages",
  "browser",
  "searches",
  "apis",
  "code",
  "mail",
  "calendars",
  "models",
] as const satisfies readonly Use[];

/** Chosen in a new one: what meets sites that refuse servers. */
export const waysOutFirst: Use[] = ["pages", "browser", "searches"];

/** These stop working for the person when the way out does. */
export const waysOutDaily: Use[] = ["mail", "calendars", "models"];

const TELLS: Use[] = ["pages", "browser", "searches", "apis"];

/** The choices of one use: only some learn that a site refused the server. */
export const rulesOf = (use: Use): Rule[] =>
  TELLS.includes(use) ? ["refused", "sites", "always"] : ["sites", "always"];

/** When one use takes the way out, as the server decides it (`Use::rule`). */
export function ruleOf(way: Pick<WayOut, "rule" | "own_rules">, use: Use): Rule {
  const rule = way.own_rules[use] ?? way.rule;
  return rule === "refused" && waysOutDaily.includes(use) ? "always" : rule;
}

/** Whether one of its uses is only for the sites it names. */
export const namesSites = (way: Pick<WayOut, "uses" | "rule" | "own_rules">) =>
  way.rule === "sites" || way.uses.some((u) => ruleOf(way, u) === "sites");

/** Whether its uses do not all follow the same choice. */
export const ownChoices = (way: Pick<WayOut, "uses" | "rule" | "own_rules">) =>
  way.uses.some((u) => (way.own_rules[u] ?? way.rule) !== way.rule);

export type ProxyAddress = {
  kind?: "http" | "socks5";
  host: string;
  port: string;
  username: string;
  password: string;
};

/**
 * The address of a proxy as services write it, taken apart: `socks5://name:password@host:1080`,
 * `host:port:name:password` or `host:port`. Null when it is only a name, which stays as it is typed.
 */
export function readProxy(text: string): ProxyAddress | null {
  const s = text.trim();
  if (/^[a-z][a-z0-9]*:\/\//i.test(s)) {
    let url: URL;
    try {
      // The rules of a web address, whatever the kind: a browser reads `socks5://` differently.
      url = new URL(s.replace(/^[^:]+/, "http"));
    } catch {
      return null;
    }
    const socks = /^socks/i.test(s);
    if (!url.hostname) return null;
    return {
      kind: socks ? "socks5" : "http",
      host: url.hostname,
      port: url.port || (socks ? "1080" : /^https/i.test(s) ? "443" : "80"),
      username: decode(url.username),
      password: decode(url.password),
    };
  }
  const parts = /^([^\s:/@]+):(\d{1,5})(?::([^\s:]+):(\S+))?$/.exec(s);
  if (!parts) return null;
  return { host: parts[1]!, port: parts[2]!, username: parts[3] ?? "", password: parts[4] ?? "" };
}

function decode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}
