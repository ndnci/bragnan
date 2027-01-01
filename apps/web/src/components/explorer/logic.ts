// The file explorer without its screen (ADR-0276): what is shown, in which order, and what is chosen by the pointer and the keyboard.

import type { FileEntry, Folder } from "@/lib/api";

/** A file or a folder, as the explorer handles both. */
export type Item = {
  key: string;
  id: string;
  name: string;
  modified: string;
  favorite: boolean;
  canEdit: boolean;
} & ({ folder: Folder; file?: undefined } | { file: FileEntry; folder?: undefined });

export const VIEWS = ["icons", "list", "details"] as const;
export type View = (typeof VIEWS)[number];

export const SORTS = ["name", "modified", "size", "type"] as const;
export type Sort = (typeof SORTS)[number];

/** How this device shows files: one choice for every folder. */
export interface Look {
  view: View;
  sort: Sort;
  down: boolean;
  /** Those whose name begins with a dot. */
  hidden: boolean;
  side: boolean;
  /** The parts of the side that are folded. */
  folded: string[];
}

export const LOOK: Look = { view: "icons", sort: "name", down: false, hidden: true, side: true, folded: [] };

/** What was kept, whatever an older version of the app or a person wrote there. */
export function lookFrom(kept: unknown): Look {
  const k = (typeof kept === "object" && kept ? kept : {}) as Partial<Record<keyof Look, unknown>>;
  const yes = (v: unknown, otherwise: boolean) => (typeof v === "boolean" ? v : otherwise);
  return {
    view: VIEWS.find((v) => v === k.view) ?? LOOK.view,
    sort: SORTS.find((s) => s === k.sort) ?? LOOK.sort,
    down: yes(k.down, LOOK.down),
    hidden: yes(k.hidden, LOOK.hidden),
    side: yes(k.side, LOOK.side),
    folded: Array.isArray(k.folded) ? k.folded.filter((f): f is string => typeof f === "string") : [],
  };
}

export const itemsOf = (folders: Folder[], files: FileEntry[]): Item[] => [
  ...folders.map((folder): Item => ({
    key: `d${folder.id}`,
    id: folder.id,
    name: folder.name,
    modified: folder.deleted_at ?? folder.updated_at,
    favorite: folder.favorite,
    canEdit: folder.can_edit,
    folder,
  })),
  ...files.map((file): Item => ({
    key: `f${file.id}`,
    id: file.id,
    name: file.name,
    modified: file.deleted_at ?? file.updated_at,
    favorite: file.favorite,
    canEdit: file.can_edit,
    file,
  })),
];

const isHidden = (name: string) => name.startsWith(".");
const ending = (name: string) => (name.lastIndexOf(".") > 0 ? name.slice(name.lastIndexOf(".") + 1) : "");

/** Folders first, then by what is asked; "2" comes before "10", and equal ones by name. */
export function shown(items: Item[], look: Pick<Look, "sort" | "down" | "hidden">, language: string): Item[] {
  const names = new Intl.Collator(language, { numeric: true, sensitivity: "base" });
  const byName = (a: Item, b: Item) => names.compare(a.name, b.name);
  const by: Record<Sort, (a: Item, b: Item) => number> = {
    name: byName,
    modified: (a, b) => Date.parse(a.modified) - Date.parse(b.modified),
    size: (a, b) =>
      a.file && b.file ? a.file.size - b.file.size : (a.folder?.items ?? 0) - (b.folder?.items ?? 0),
    type: (a, b) => names.compare(ending(a.name), ending(b.name)),
  };
  return items
    .filter((i) => look.hidden || !isHidden(i.name))
    .sort(
      (a, b) =>
        Number(!!b.folder) - Number(!!a.folder) || (look.down ? -1 : 1) * by[look.sort](a, b) || byName(a, b),
    );
}

export const hiddenIn = (items: Item[]) => items.filter((i) => isHidden(i.name)).length;

/** What is chosen, the one the keyboard is on, and the one a range starts from. */
export interface Chosen {
  keys: ReadonlySet<string>;
  at?: string;
  from?: string;
}

export const NOTHING: Chosen = { keys: new Set() };

export const only = (key: string): Chosen => ({ keys: new Set([key]), at: key, from: key });

/** Ctrl or ⌘: one more, or one less. */
export function toggled(c: Chosen, key: string): Chosen {
  const keys = new Set(c.keys);
  if (!keys.delete(key)) keys.add(key);
  return { keys, at: key, from: key };
}

/** Shift: from where it started to here. */
export function upTo(c: Chosen, key: string, order: string[]): Chosen {
  const from = c.from !== undefined && order.includes(c.from) ? c.from : key;
  const [a, b] = [order.indexOf(from), order.indexOf(key)].sort((x, y) => x - y) as [number, number];
  return { keys: new Set(order.slice(a, b + 1)), at: key, from };
}

/** What is no longer there is no longer chosen: moved, deleted, or by somebody else. */
export function stillThere(c: Chosen, order: string[]): Chosen {
  const keys = [...c.keys].filter((k) => order.includes(k));
  const at = c.at !== undefined && order.includes(c.at) ? c.at : undefined;
  return keys.length === c.keys.size && at === c.at ? c : { keys: new Set(keys), at, from: at };
}

/** Where a key of the keyboard goes, from `at`: `across` things are in a line. */
export function stepTo(
  order: string[],
  at: string | undefined,
  key: string,
  across: number,
): string | undefined {
  if (key === "End") return order.at(-1);
  const i = at === undefined ? -1 : order.indexOf(at);
  if (key === "Home" || i < 0) return order[0];
  const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: across, ArrowUp: -across }[key] ?? 0;
  const to = order[i + step];
  if (to !== undefined) return to;
  // Down to the last line, which may be shorter: its last one.
  const shorter = key === "ArrowDown" && Math.floor(i / across) < Math.floor((order.length - 1) / across);
  return shorter ? order.at(-1) : order[i];
}

/** The one whose name begins with what was typed, after the one the keyboard is on. */
export function typed(
  items: Item[],
  at: string | undefined,
  letters: string,
  language: string,
): string | undefined {
  const same = new Intl.Collator(language, { sensitivity: "base", usage: "search" });
  const i = items.findIndex((x) => x.key === at);
  // A second letter stays on the same one if it still fits.
  const first = letters.length > 1 ? Math.max(i, 0) : i + 1;
  return [...items.slice(first), ...items.slice(0, first)].find(
    (x) => same.compare(x.name.slice(0, letters.length), letters) === 0,
  )?.key;
}

/** Whether `to` is one of these folders or inside one of them: a folder cannot be put into itself. */
export function insideOne(
  to: string | undefined,
  moved: ReadonlySet<string>,
  folders: Pick<Folder, "id" | "parent_id">[],
): boolean {
  const parents = new Map(folders.map((f) => [f.id, f.parent_id]));
  for (let at: string | null | undefined = to, n = 0; at && n < 64; at = parents.get(at), n += 1)
    if (moved.has(at)) return true;
  return false;
}

/** The part of a name that is chosen when it is written again: all but its ending, as on a computer. */
export function nameEnd(name: string, folder: boolean): number {
  const dot = name.lastIndexOf(".");
  return folder || dot <= 0 ? name.length : dot;
}

/** What is chosen with the explorer for another screen: one file, several, or a folder. */
export type What = "file" | "files" | "folder";

/** Whether something can be chosen for `what`. A file with a virus is given to nothing. */
export function choosable(
  item: Pick<Item, "folder" | "file">,
  what: What,
  fits?: (file: FileEntry) => boolean,
): boolean {
  if (what === "folder") return !!item.folder;
  return !!item.file && item.file.scan_status !== "infected" && (fits?.(item.file) ?? true);
}
