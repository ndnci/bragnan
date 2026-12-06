// The host side of the app interface bridge (host API 1, docs/apps/interfaces.md). Messages come
// from third-party code: everything is checked before use.

export const PROTOCOL = 1;
export const MAX_ARGS_BYTES = 64 * 1024;
export const MAX_IN_FLIGHT = 8;

export type BridgeRequest =
  | { type: "ready" }
  | { type: "resize"; height: number }
  | { type: "call"; id: string; tool: string; args: Record<string, unknown> };

const TOOL = /^[a-z0-9_]{1,32}$/;
const ID = /^[A-Za-z0-9_-]{1,64}$/;

/** A well-formed request from the frame, or `null` for anything else (ignored). */
export function parseRequest(data: unknown): BridgeRequest | null {
  if (typeof data !== "object" || data === null) return null;
  const m = data as Record<string, unknown>;
  if (m.bragnan !== PROTOCOL || typeof m.type !== "string") return null;
  switch (m.type) {
    case "ready":
      return { type: "ready" };
    case "resize":
      return typeof m.height === "number" && Number.isFinite(m.height)
        ? { type: "resize", height: m.height }
        : null;
    case "call": {
      if (typeof m.id !== "string" || !ID.test(m.id)) return null;
      if (typeof m.tool !== "string" || !TOOL.test(m.tool)) return null;
      const args = m.args ?? {};
      if (typeof args !== "object" || args === null || Array.isArray(args)) return null;
      let size: number;
      try {
        size = JSON.stringify(args).length;
      } catch {
        return null;
      }
      if (size > MAX_ARGS_BYTES) return null;
      return { type: "call", id: m.id, tool: m.tool, args: args as Record<string, unknown> };
    }
    default:
      return null;
  }
}

/** Frame height in pixels, kept within reason whatever the page asks. */
export function frameHeight(requested: number): number {
  return Math.round(Math.min(1600, Math.max(160, requested)));
}
