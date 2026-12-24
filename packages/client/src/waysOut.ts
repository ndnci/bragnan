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
