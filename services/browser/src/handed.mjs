// @ts-check
// The files a person gives to a page while they drive it (ADR-0242): written on the disk of the browser's
// container, never in its memory, and gone with it. A page asks for them with its own "choose a file"; which files,
// and from where, is chosen in the live view.

import { appendFile, mkdir, rm, statfs } from "node:fs/promises";
import { join } from "node:path";
import { fileName, refusal } from "./rules.mjs";

/** All the files one browser holds. */
export const MAX_HANDED = 1024 * 1024 * 1024;
/** What stays free on the disk of the server, whatever is given. */
export const KEPT_FREE = 2 * 1024 * 1024 * 1024;
/** How many files answer one page. */
export const MAX_AT_ONCE = 20;

const REF = /^[0-9a-f]{32}$/;
const BASE64 = /^[A-Za-z0-9+/]*={0,2}$/;

/** @typedef {{ path: string, size: number, had: number, parts: number }} Held */

export class Handed {
  /** @type {Map<string, Held>} */
  #held = new Map();
  #dir;
  #free;

  /**
   * @param {string} dir a folder of the container's own disk
   * @param {(dir: string) => Promise<number>} [free] how much of that disk is free
   */
  constructor(dir, free = freeOf) {
    this.#dir = dir;
    this.#free = free;
  }

  /** What the files take, those still coming included. */
  get size() {
    return [...this.#held.values()].reduce((sum, f) => sum + f.size, 0);
  }

  /**
   * A part of a file: the first says its name and its size, the others follow in order.
   * @param {Record<string, unknown>} p @returns {Promise<{ whole: boolean }>}
   */
  async add(p) {
    const { ref, seq, data, size } = p;
    if (typeof ref !== "string" || !REF.test(ref))
      throw refusal("The file has no name here.", "invalid_file");
    if (typeof data !== "string" || !BASE64.test(data))
      throw refusal("A part is base64 data.", "invalid_file");
    if (seq === 0) await this.#start(ref, p.name, size);
    const file = this.#held.get(ref);
    if (!file || seq !== file.parts) {
      await this.drop(ref);
      throw refusal("The parts of the file came out of order.", "invalid_file");
    }
    const bytes = Buffer.from(data, "base64");
    if (file.had + bytes.length > file.size) {
      await this.drop(ref);
      throw refusal("The file is larger than it said.", "invalid_file");
    }
    try {
      await appendFile(file.path, bytes);
    } catch {
      await this.drop(ref);
      throw refusal("There is no room left on the server for this file.", "invalid_no_room");
    }
    file.parts += 1;
    file.had += bytes.length;
    return { whole: file.had === file.size };
  }

  /** @param {string} ref @param {unknown} name @param {unknown} size */
  async #start(ref, name, size) {
    if (typeof size !== "number" || !Number.isInteger(size) || size < 1)
      throw refusal("The file is empty.", "invalid_file");
    await this.drop(ref);
    if (this.size + size > MAX_HANDED)
      throw refusal(
        `The files given to one browser take ${MAX_HANDED / 1024 / 1024} MB at most.`,
        "invalid_too_large",
      );
    if ((await this.#free(this.#dir)) < size + KEPT_FREE)
      throw refusal("There is not enough room left on the server for this file.", "invalid_no_room");
    // Each in a folder of its own: two files may have the same name, and the page sees the name.
    const folder = join(this.#dir, ref);
    await mkdir(folder, { recursive: true });
    const path = join(folder, fileName(typeof name === "string" ? name : ""));
    this.#held.set(ref, { path, size, had: 0, parts: 0 });
  }

  /** Where whole files are. @param {unknown} refs @returns {string[]} */
  paths(refs) {
    if (!Array.isArray(refs) || refs.length === 0 || refs.length > MAX_AT_ONCE)
      throw refusal(`Between 1 and ${MAX_AT_ONCE} files.`, "invalid_file");
    return refs.map((ref) => {
      const file = this.#held.get(ref);
      if (!file || file.had !== file.size) throw refusal("This file did not arrive whole.", "invalid_file");
      return file.path;
    });
  }

  /** @param {string} ref */
  async drop(ref) {
    if (!this.#held.delete(ref)) return;
    await rm(join(this.#dir, ref), { recursive: true, force: true }).catch(() => undefined);
  }
}

/** @param {string} dir */
async function freeOf(dir) {
  const s = await statfs(dir).catch(() => null);
  return s ? s.bavail * s.bsize : 0;
}
