/**
 * What holds a request, a file or a program back, and what can be done about it (ADR-0142): the same list as the
 * server's (`contracts/blocks.json`), for the web and the phone.
 */
import contract from "../../../contracts/blocks.json";

export type BlockKind = keyof typeof contract.kinds;

export interface Blocked {
  kind: string;
  /** How much is used, and how much may be. */
  used?: number | null;
  limit?: number | null;
  /** What this server could take, when that is known. */
  recommended?: number | null;
}

interface Ways {
  wait?: boolean;
  free?: string;
  raise?: { screen: string };
  look?: string;
  server?: boolean;
}

const KINDS: Record<string, Ways> = contract.kinds;

export interface BlockButton {
  way: "free" | "raise" | "look";
  /** The screen it opens. */
  path: string;
}

export interface BlockWays {
  kind: BlockKind;
  /** It goes on by itself. */
  wait: boolean;
  buttons: BlockButton[];
  /** The most this server can take; 0 when it has no room for more, null when that is not known. */
  room: number | null;
  /** Only someone who runs the server can allow more, and this person does not. */
  ask: boolean;
}

/** What to propose; null for a kind of a newer server. */
export function blockWays(blocked: Blocked, runsServer: boolean): BlockWays | null {
  const ways = KINDS[blocked.kind];
  if (!ways) return null;
  const { limit, recommended } = blocked;
  const full = limit != null && recommended != null && recommended <= limit;
  const room = !runsServer || recommended == null ? null : full ? 0 : recommended;
  const buttons: BlockButton[] = [];
  if (ways.free) buttons.push({ way: "free", path: ways.free });
  if (ways.raise && runsServer && !full) buttons.push({ way: "raise", path: ways.raise.screen });
  if (ways.look && (runsServer || !ways.look.startsWith("/admin/")))
    buttons.push({ way: "look", path: ways.look });
  return {
    kind: blocked.kind as BlockKind,
    wait: ways.wait === true,
    buttons,
    room,
    ask: !!ways.raise && !runsServer && !full,
  };
}

/** What a server said of it, when it is well formed. */
export function blockedOf(value: unknown): Blocked | null {
  if (typeof value !== "object" || value === null) return null;
  const { kind, used, limit, recommended } = value as Record<string, unknown>;
  if (typeof kind !== "string" || !(kind in KINDS)) return null;
  const number = (n: unknown) => (typeof n === "number" ? n : null);
  return { kind, used: number(used), limit: number(limit), recommended: number(recommended) };
}
