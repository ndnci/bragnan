/**
 * The page of another site, and code somebody pasted, on a page of the person (ADR-0295). The code runs in a document of
 * no site at all: it has neither the session of the person, nor what this Bragnan knows, nor the page around it. What it
 * may reach is the policy made here, the same one on the web, on the phone and in the demo.
 */
import { siteAddress } from "./pages";

/** What the code may use. Alone: only what is in it. `outside`: a person let it reach other sites, over HTTPS. */
export const policyOf = (outside: boolean): string =>
  (outside
    ? [
        "default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'",
        "connect-src https: wss: data: blob:",
        "form-action https:",
      ]
    : [
        "default-src 'none'",
        "script-src 'unsafe-inline' 'unsafe-eval'",
        "style-src 'unsafe-inline'",
        "img-src data: blob:",
        "media-src data: blob:",
        "font-src data:",
        "worker-src blob:",
        "form-action 'none'",
      ]
  )
    .concat("object-src 'none'", "base-uri 'none'")
    .join("; ");

/** What a frame of code may do. Never `allow-same-origin`: it would be at home here. A link opens a tab once it may reach sites. */
export const sandboxOf = (outside: boolean): string =>
  outside
    ? "allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox"
    : "allow-scripts allow-forms";

/** What a frame of another site may do there, where it is at home: everything but take the place of this page. */
export const SITE_SANDBOX =
  "allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox allow-presentation allow-downloads";
export const SITE_ALLOW = "autoplay; encrypted-media; fullscreen; picture-in-picture";

/** Whether the code is a whole document: it has its own looks then. */
export const isWhole = (code: string): boolean =>
  /^\s*(?:<!--[\s\S]*?-->\s*)*<(?:!doctype|html)\b/i.test(code);

/** The document to show. A few lines of code get the letters and the colours of the page; a whole document has its own. */
export function documentOf(code: string, { dark, policy }: { dark: boolean; policy?: string }): string {
  // Before anything of the code: a policy counts from where it is read.
  const meta = policy ? `<meta http-equiv="content-security-policy" content="${policy}">` : "";
  const first = `<meta charset="utf-8">${meta}<meta name="viewport" content="width=device-width,initial-scale=1">`;
  if (isWhole(code))
    return `<!doctype html>${first}${code.replace(/^\s*(?:<!--[\s\S]*?-->\s*)*<!doctype[^>]*>/i, "")}`;
  const ink = dark ? "#eceaf4" : "#232136";
  return `<!doctype html>${first}<style>:root{color-scheme:${dark ? "dark" : "light"}}body{margin:0;padding:12px;font:15px/1.5 system-ui,sans-serif;color:${ink};background:transparent}</style>${code}`;
}

const FRAME = /<iframe\b[^>]*?\ssrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))/i;

/** The address of a site, from what was pasted: an address, or the code a site gives to show it, whose address is taken. */
export function frameAddress(said: string): string | null {
  const code = FRAME.exec(said);
  const address = (code ? (code[1] ?? code[2] ?? code[3] ?? "") : said).trim().replaceAll("&amp;", "&");
  return siteAddress(address.startsWith("//") ? `https:${address}` : address);
}

/** The address in a code that is one frame and nothing else: the widget of a site shows it better. */
export const onlyFrame = (code: string): string | null =>
  /^\s*<iframe\b[^>]*>\s*(?:<\/iframe>)?\s*$/i.test(code) ? frameAddress(code) : null;

/** Whether the code names other sites: alone, a part of it would be missing. */
export const namesSites = (code: string): boolean =>
  /(?:https?:)?\/\/[a-z0-9-]+(?:\.[a-z0-9-]+)+/i.test(
    code.replace(/\bxmlns(?::\w+)?\s*=\s*(?:"[^"]*"|'[^']*')/gi, ""),
  );

/** What the page of a frame answers once it is there, and what it is then given (`apps/web/src/lib/embedFrames.ts`). */
export const READY = "bragnan-frame-ready";

/** The address of the page that holds the code, or a site (`apps/web/src/proxy.ts`). */
export const EMBED = { site: "/embed/site", alone: "/embed/alone", outside: "/embed/outside" } as const;
