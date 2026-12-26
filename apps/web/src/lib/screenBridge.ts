// The host side of the screens of connected services (MCP Apps, ADR-0165): JSON-RPC over `postMessage` with a
// page that is the service's own code. Everything it says is checked before use.

export const REVISION = "2026-01-26";
export const MAX_MESSAGE = 128 * 1024;
export const MAX_IN_FLIGHT = 8;
/** Longest message a page may write for the person to send. */
const MAX_TEXT = 4000;

export type ScreenId = string | number;

export type ScreenRequest =
  | { type: "initialize"; id: ScreenId; modes: string[] | null }
  | { type: "initialized" }
  | { type: "ping"; id: ScreenId }
  | { type: "size"; height: number }
  | { type: "call"; id: ScreenId; tool: string; args: Record<string, unknown> }
  | { type: "link"; id: ScreenId; url: string }
  | { type: "message"; id: ScreenId; text: string }
  | { type: "mode"; id: ScreenId; mode: string }
  /** A request that is wrong, or that Bragnan does not answer: refused with a code. */
  | { type: "refuse"; id: ScreenId; code: number; message: string };

const record = (v: unknown): Record<string, unknown> | null =>
  typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : null;

const wrong = (id: ScreenId, message: string): ScreenRequest => ({
  type: "refuse",
  id,
  code: -32602,
  message,
});

/** The words of a message: one block of text, or several. */
function wordsOf(content: unknown): string {
  return (Array.isArray(content) ? content : [content])
    .map((c) => record(c))
    .flatMap((c) => (c?.type === "text" && typeof c.text === "string" ? [c.text] : []))
    .join("\n")
    .trim()
    .slice(0, MAX_TEXT);
}

/** An address a page may ask to open: another site, over HTTPS, without a name or a password in it. */
export function linkOf(raw: unknown): string | null {
  if (typeof raw !== "string" || raw.length > 2000) return null;
  try {
    const url = new URL(raw);
    return url.protocol === "https:" && !url.username && !url.password ? url.href : null;
  } catch {
    return null;
  }
}

/** What the page asks, or `null` for anything that is not for the host. */
export function readScreen(data: unknown): ScreenRequest | null {
  const m = record(data);
  if (!m || m.jsonrpc !== "2.0" || typeof m.method !== "string") return null;
  const params = record(m.params) ?? {};
  const id = typeof m.id === "string" || typeof m.id === "number" ? m.id : null;
  if (id === null) {
    if (m.method === "ui/notifications/initialized") return { type: "initialized" };
    if (m.method === "ui/notifications/size-changed")
      return typeof params.height === "number" && Number.isFinite(params.height)
        ? { type: "size", height: params.height }
        : null;
    return null;
  }
  if (typeof id === "string" && id.length > 200) return null;
  let size: number;
  try {
    size = JSON.stringify(params).length;
  } catch {
    return null;
  }
  if (size > MAX_MESSAGE) return wrong(id, "Too large");
  switch (m.method) {
    case "ui/initialize": {
      const modes = record(params.appCapabilities)?.availableDisplayModes;
      return {
        type: "initialize",
        id,
        modes: Array.isArray(modes) ? modes.filter((x): x is string => typeof x === "string") : null,
      };
    }
    case "ping":
      return { type: "ping", id };
    case "tools/call": {
      const args = params.arguments === undefined ? {} : record(params.arguments);
      return typeof params.name === "string" && /^[A-Za-z0-9_.-]{1,128}$/.test(params.name) && args
        ? { type: "call", id, tool: params.name, args }
        : wrong(id, "Invalid tool call");
    }
    case "ui/open-link": {
      const url = linkOf(params.url);
      return url ? { type: "link", id, url } : wrong(id, "Invalid URL");
    }
    case "ui/message": {
      const text = params.role === "user" ? wordsOf(params.content) : "";
      return text ? { type: "message", id, text } : wrong(id, "Invalid message format");
    }
    case "ui/request-display-mode":
      return { type: "mode", id, mode: typeof params.mode === "string" ? params.mode : "" };
    default:
      return { type: "refuse", id, code: -32601, message: "Method not found" };
  }
}

export const answer = (id: ScreenId, result: object) => ({ jsonrpc: "2.0", id, result });
export const refuse = (id: ScreenId, code: number, message: string) => ({
  jsonrpc: "2.0",
  id,
  error: { code, message },
});
export const notice = (method: string, params: object) => ({ jsonrpc: "2.0", method, params });

/** Height of the frame in pixels, kept within reason whatever the page asks. */
export function screenHeight(asked: number): number {
  return Math.round(Math.min(1200, Math.max(48, asked)));
}

/** The names the extension gives to colours and shapes, and what they are here. */
const COLOURS: Record<string, string> = {
  "--color-background-primary": "--surface",
  "--color-background-secondary": "--surface-2",
  "--color-background-tertiary": "--bg",
  "--color-background-inverse": "--ink",
  "--color-text-primary": "--ink",
  "--color-text-secondary": "--muted",
  "--color-text-tertiary": "--muted",
  "--color-text-inverse": "--bg",
  "--color-text-info": "--accent",
  "--color-text-danger": "--danger",
  "--color-text-success": "--ok",
  "--color-text-warning": "--warn",
  "--color-border-primary": "--line",
  "--color-border-secondary": "--line",
  "--color-border-tertiary": "--line",
  "--color-ring-primary": "--accent",
  "--font-sans": "--font-sans",
};

const SHAPES: Record<string, string> = {
  "--border-radius-xs": "4px",
  "--border-radius-sm": "6px",
  "--border-radius-md": "10px",
  "--border-radius-lg": "14px",
  "--border-radius-xl": "20px",
  "--border-radius-full": "9999px",
  "--border-width-regular": "1px",
};

/** The look of Bragnan for the page, read from the styles of the screen around it. */
export function lookOf(read: (name: string) => string): Record<string, string> {
  const out: Record<string, string> = { ...SHAPES };
  for (const [theirs, ours] of Object.entries(COLOURS)) {
    const value = read(ours).trim();
    if (value) out[theirs] = value;
  }
  return out;
}
