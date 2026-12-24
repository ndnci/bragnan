/**
 * Which answers can be kept as an app (ADR-0139): those that do something once they are written. The
 * server decides it the same way (`crates/views/src/page.rs`); `contracts/answer-apps.json` checks both.
 */
import { parseMarkdown, type Block } from "./markdown";

/** How deep views are looked for inside the texts of others. */
const DEPTH = 4;

type Data = Record<string, unknown>;
const isData = (v: unknown): v is Data => typeof v === "object" && v !== null && !Array.isArray(v);

function* blocksOf(blocks: readonly Block[]): Generator<Block> {
  for (const block of blocks) {
    yield block;
    if (block.kind === "quote") yield* blocksOf(block.blocks);
    if (block.kind === "list") for (const item of block.items) yield* blocksOf(item.blocks);
  }
}

/** Every view of a text, those inside the texts of others too. */
function* viewsOf(text: string, depth = 0): Generator<{ name: string; data: Data }> {
  if (depth > DEPTH || !text.includes("view:")) return;
  for (const block of blocksOf(parseMarkdown(text))) {
    if (block.kind !== "code" || !block.closed || !block.lang.startsWith("view:")) continue;
    let data: unknown;
    try {
      data = JSON.parse(block.text);
    } catch {
      continue;
    }
    if (!isData(data)) continue;
    yield { name: block.lang.slice("view:".length), data };
    yield* inside(data, depth + 1);
  }
}

function* inside(value: unknown, depth: number): Generator<{ name: string; data: Data }> {
  if (typeof value === "string") yield* viewsOf(value, depth);
  else if (Array.isArray(value)) for (const v of value) yield* inside(v, depth);
  else if (isData(value)) for (const v of Object.values(value)) yield* inside(v, depth);
}

/** Whether a button somewhere in a view sends to an API. */
function sends(value: unknown): boolean {
  if (Array.isArray(value)) return value.some(sends);
  if (!isData(value)) return false;
  return Object.entries(value).some(([key, v]) =>
    key === "actions" ? Array.isArray(v) && v.some((a) => isData(a) && isData(a.call)) : sends(v),
  );
}

/** Whether an answer has settings, quantities, or reads or sends to an API. */
export function canBeApp(answer: string): boolean {
  for (const { name, data } of viewsOf(answer)) {
    if (name === "controls" || isData(data.source) || sends(data)) return true;
    const items = Array.isArray(data.items) ? data.items : [];
    if (name === "cards" && items.some((i) => isData(i) && isData(i.quantity))) return true;
  }
  return false;
}

/** The place of a page of an app, where an answer has its request: what is ticked is kept under it. */
export const appPlace = (app: string) => `app:${app}`;

/** The app a place is of; null for the request of an answer. */
export const appOfPlace = (place: string) => (place.startsWith("app:") ? place.slice("app:".length) : null);

/** A permission of an app about an API of its page: `api_read:shop:GET /orders`. */
export function apiPermission(permission: string): { sends: boolean; api: string; asks: string } | null {
  const found = /^api_(read|send):([a-z0-9_-]+):(.+)$/s.exec(permission);
  return found && { sends: found[1] === "send", api: found[2]!, asks: found[3]! };
}
