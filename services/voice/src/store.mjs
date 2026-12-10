// @ts-check
// Where the installed models live. A file is written beside its final name, checked against the
// catalog's size and SHA-256 as it arrives, and renamed only when both match; a model counts as
// installed once all its files are there. Nothing is downloaded here: the server sends the files
// (the service itself has no way out, ADR-0031).

import { createHash } from "node:crypto";
import { createWriteStream } from "node:fs";
import { mkdir, rename, rm, stat, statfs, writeFile, access } from "node:fs/promises";
import path from "node:path";
import { modelSize } from "./catalog.mjs";

/** @typedef {import("./catalog.mjs").Model} Model */

export class UploadError extends Error {
  /** @param {number} status @param {string} message */
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

export class Store {
  /** @param {string} dir @param {Model[]} catalog */
  constructor(dir, catalog) {
    this.dir = dir;
    this.catalog = new Map(catalog.map((m) => [m.id, m]));
    /** @type {Map<string, { received: number, total: number }>} */
    this.uploads = new Map();
  }

  /** @param {string} id */
  model(id) {
    return this.catalog.get(id) ?? null;
  }

  /** @param {string} id @param {string} [file] */
  path(id, file) {
    return file ? path.join(this.dir, id, file) : path.join(this.dir, id);
  }

  /** @param {string} id */
  async installed(id) {
    try {
      await access(path.join(this.dir, id, ".complete"));
      return true;
    } catch {
      return false;
    }
  }

  /** Free space where models are kept, in MB (null when it cannot be read). */
  async diskFreeMb() {
    try {
      await mkdir(this.dir, { recursive: true });
      const s = await statfs(this.dir);
      return Math.floor((s.bavail * s.bsize) / (1024 * 1024));
    } catch {
      return null;
    }
  }

  /**
   * Receives one of a model's files.
   * @param {string} id
   * @param {string} name
   * @param {AsyncIterable<Buffer>} body
   */
  async receive(id, name, body) {
    const model = this.model(id);
    const file = model?.files.find((f) => f.name === name);
    if (!model || !file) throw new UploadError(404, "This model or file is not in the catalog.");
    const key = `${id}/${name}`;
    if (this.uploads.has(key)) throw new UploadError(409, "This file is already being received.");
    const free = await this.diskFreeMb();
    if (free !== null && free * 1024 * 1024 < file.size + 100 * 1024 * 1024) {
      throw new UploadError(507, "There is not enough free space for this model.");
    }
    const progress = { received: 0, total: file.size };
    this.uploads.set(key, progress);
    const dir = this.path(id);
    const part = path.join(dir, `${name}.part`);
    try {
      await mkdir(dir, { recursive: true });
      const hash = createHash("sha256");
      const out = createWriteStream(part, { mode: 0o640 });
      try {
        for await (const chunk of body) {
          progress.received += chunk.length;
          if (progress.received > file.size)
            throw new UploadError(422, "The file is larger than the catalog says.");
          hash.update(chunk);
          if (!out.write(chunk)) await new Promise((resolve) => out.once("drain", () => resolve(undefined)));
        }
      } finally {
        await new Promise((resolve) => out.end(() => resolve(undefined)));
      }
      if (progress.received !== file.size) throw new UploadError(422, "The file is incomplete.");
      if (hash.digest("hex") !== file.sha256)
        throw new UploadError(422, "The file does not match its checksum.");
      await rename(part, path.join(dir, name));
      if (await this.#allPresent(model))
        await writeFile(path.join(dir, ".complete"), `${new Date().toISOString()}\n`);
    } catch (e) {
      await rm(part, { force: true });
      throw e;
    } finally {
      this.uploads.delete(key);
    }
  }

  /** @param {Model} model */
  async #allPresent(model) {
    for (const f of model.files) {
      try {
        if ((await stat(this.path(model.id, f.name))).size !== f.size) return false;
      } catch {
        return false;
      }
    }
    return true;
  }

  /** Progress of a model being received, if it is. @param {string} id */
  progress(id) {
    const model = this.model(id);
    if (!model) return null;
    let active = false;
    let received = 0;
    for (const f of model.files) {
      const up = this.uploads.get(`${id}/${f.name}`);
      if (up) {
        active = true;
        received += up.received;
      }
    }
    return active ? { received, total: modelSize(model) } : null;
  }

  /** @param {string} id */
  async remove(id) {
    if (!this.model(id)) throw new UploadError(404, "This model is not in the catalog.");
    await rm(this.path(id), { recursive: true, force: true });
  }
}
