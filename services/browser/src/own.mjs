// @ts-check
// Somebody's own browser (ADR-0154): one that already runs elsewhere, reached at its debugging address (CDP). The
// driver's only way out is the session's proxy, which lets it reach that address and nothing else. Playwright
// does not go through a proxy for this, so a bridge does: it listens here, and carries what it is given.
import { createServer, connect as reach, isIP } from "node:net";
import { connect as secure } from "node:tls";
import { chromium } from "playwright-core";

const PATIENCE = 15_000;
const MAX_HEAD = 64 * 1024;

/** @typedef {{ host: string, port: number, tls: boolean, http: boolean, path: string }} Address */

/** Where it is, from what the administrator wrote. @param {string | undefined} raw @returns {Address} */
export function addressOf(raw) {
  let url;
  try {
    url = new URL(raw ?? "");
  } catch {
    throw new Error("The address of this browser is not an address.");
  }
  const tls = url.protocol === "wss:" || url.protocol === "https:";
  if (!tls && url.protocol !== "ws:" && url.protocol !== "http:")
    throw new Error("The address of this browser starts with ws, wss, http or https.");
  return {
    host: url.hostname.replace(/^\[|\]$/g, ""),
    port: Number(url.port) || (tls ? 443 : 80),
    tls,
    http: url.protocol.startsWith("http"),
    path: url.pathname + url.search,
  };
}

/** The name the other side is given for itself. Chrome answers to an address or to `localhost`, and to no other
 * name, so that no page can reach it; a service behind HTTPS wants its own. @param {Address} a */
export function hostOf(a) {
  const name = a.tls || isIP(a.host) ? a.host : "localhost";
  return `${isIP(name) === 6 ? `[${name}]` : name}:${a.port}`;
}

/** The first lines of a request, for the other side. @param {string} head @param {Address} a */
export function headFor(head, a) {
  return head.replace(/^host:.*$/im, `Host: ${hostOf(a)}`);
}

/** Reads up to the end of the first lines. @param {import("node:stream").Duplex} s @returns {Promise<{ head: string, rest: Buffer }>} */
function firstLines(s) {
  return new Promise((resolve, reject) => {
    let all = Buffer.alloc(0);
    const stop = (/** @type {Error | null} */ e, /** @type {number} */ end) => {
      s.off("data", more);
      s.off("error", failed);
      s.off("close", closed);
      s.pause();
      if (e) reject(e);
      else resolve({ head: all.subarray(0, end).toString("latin1"), rest: all.subarray(end) });
    };
    const failed = (/** @type {Error} */ e) => stop(e, 0);
    const closed = () => stop(new Error("The connection was closed."), 0);
    const more = (/** @type {Buffer} */ d) => {
      all = Buffer.concat([all, d]);
      const end = all.indexOf("\r\n\r\n");
      if (end >= 0) stop(null, end + 4);
      else if (all.length > MAX_HEAD) stop(new Error("The answer is too long."), 0);
    };
    s.on("data", more);
    s.once("error", failed);
    s.once("close", closed);
    s.resume();
  });
}

/** A connection to it, through the proxy. @param {Address} a @param {string | undefined} proxy
 * @returns {Promise<import("node:net").Socket>} */
async function connection(a, proxy) {
  const by = proxy ? new URL(proxy) : null;
  const s = by ? reach(Number(by.port), by.hostname) : reach(a.port, a.host);
  s.setTimeout(PATIENCE, () => s.destroy(new Error("This browser did not answer in time.")));
  await new Promise((resolve, reject) => {
    s.once("connect", resolve);
    s.once("error", reject);
  });
  if (by) {
    const to = `${isIP(a.host) === 6 ? `[${a.host}]` : a.host}:${a.port}`;
    s.write(`CONNECT ${to} HTTP/1.1\r\nHost: ${to}\r\n\r\n`);
    const { head, rest } = await firstLines(s);
    if (!/^HTTP\/1\.[01] 200/.test(head)) {
      s.destroy();
      throw new Error("This browser could not be reached at its address.");
    }
    if (rest.length) s.unshift(rest);
  }
  if (!a.tls) {
    s.setTimeout(0);
    return s;
  }
  const t = secure({ socket: s, host: a.host, ...(isIP(a.host) ? {} : { servername: a.host }) });
  await new Promise((resolve, reject) => {
    t.once("secureConnect", resolve);
    t.once("error", reject);
  });
  s.setTimeout(0);
  return t;
}

/** The address of its socket: what it was given, or what the browser says at its HTTP address.
 * @param {Address} a @param {string | undefined} proxy @returns {Promise<string>} the path */
async function socketPath(a, proxy) {
  // With a path of its own, it is the socket of a service that says so with http(s).
  if (!a.http || a.path.replace(/\?.*$/, "") !== "/") return a.path;
  const s = await connection(a, proxy);
  const query = a.path.slice(1);
  s.write(`GET /json/version${query} HTTP/1.1\r\nHost: ${hostOf(a)}\r\nConnection: close\r\n\r\n`);
  const { head, rest } = await firstLines(s);
  let body = rest.toString("utf8");
  s.setTimeout(PATIENCE, () => s.destroy());
  const length = Number(/^content-length: *(\d+)/im.exec(head)?.[1] ?? NaN);
  // It may all be there already, and nothing more ever come.
  if (!(Buffer.byteLength(body) >= length))
    for await (const d of s) {
      body += d.toString("utf8");
      if (Buffer.byteLength(body) >= length || body.length > MAX_HEAD) break;
    }
  s.destroy();
  const said = /"webSocketDebuggerUrl"\s*:\s*"([^"]+)"/.exec(body)?.[1];
  if (!/^HTTP\/1\.[01] 200/.test(head) || !said)
    throw new Error("There is no browser that can be driven at this address.");
  const url = new URL(said);
  // A key in the address given is asked for again at the socket.
  return url.pathname + (url.search || query);
}

/** Connects to somebody's own browser. @param {string | undefined} raw @param {string | undefined} proxy */
export async function ownBrowser(raw, proxy) {
  const a = addressOf(raw);
  const path = await socketPath(a, proxy);
  const bridge = createServer((from) => {
    from.on("error", () => from.destroy());
    void (async () => {
      const { head, rest } = await firstLines(from);
      const to = await connection(a, proxy);
      to.on("error", () => from.destroy());
      to.on("close", () => from.destroy());
      from.on("close", () => to.destroy());
      to.write(headFor(head, a), "latin1");
      if (rest.length) to.write(rest);
      from.pipe(to);
      to.pipe(from);
    })().catch(() => from.destroy());
  });
  await new Promise((resolve) => bridge.listen(0, "127.0.0.1", () => resolve(undefined)));
  bridge.unref();
  const { port } = /** @type {import("node:net").AddressInfo} */ (bridge.address());
  try {
    return await chromium.connectOverCDP(`ws://127.0.0.1:${port}${path}`, { timeout: PATIENCE });
  } catch (e) {
    bridge.close();
    // What Playwright says holds the path, and the path may hold a key.
    throw new Error("The browser at this address did not let itself be driven.", { cause: e });
  }
}
