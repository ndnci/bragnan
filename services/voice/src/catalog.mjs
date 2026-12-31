// @ts-check
// The models the voice service can run, and whether this machine is fit for each (ADR-0031).
// The catalog is a file of the repository, read once: a model that is not in it cannot be
// installed or run.

import { readFileSync, existsSync } from "node:fs";
import os from "node:os";

/**
 * @typedef {{ name: string, url: string, sha256: string, size: number }} ModelFile
 * @typedef {{ id: string, kind: "stt" | "tts" | "who", engine?: "parakeet", name: string, languages: string[], gender?: string,
 *   license: string, source: string, ram_mb: number, cores: number, files: ModelFile[] }} Model
 * @typedef {{ arch: string, cores: number, memory_mb: number, disk_free_mb: number | null,
 *   gpu: boolean }} Hardware
 * @typedef {"suited" | "limited" | "not_recommended"} Rating
 */

const ID = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;
const FILE = /^[a-z0-9][a-z0-9._-]{0,63}$/;
const HEX = /^[0-9a-f]{64}$/;

/**
 * Reads and checks a catalog: unknown shapes are refused rather than half-used.
 * @param {string} text
 * @returns {Model[]}
 */
export function parseCatalog(text) {
  const raw = JSON.parse(text);
  if (!raw || !Array.isArray(raw.models)) throw new Error("catalog: no models");
  const seen = new Set();
  return raw.models.map((/** @type {any} */ m) => {
    if (typeof m.id !== "string" || !ID.test(m.id) || seen.has(m.id))
      throw new Error(`catalog: bad id ${m.id}`);
    seen.add(m.id);
    if (!["stt", "tts", "who"].includes(m.kind)) throw new Error(`catalog: bad kind for ${m.id}`);
    if (m.engine !== undefined && !(m.kind === "stt" && m.engine === "parakeet"))
      throw new Error(`catalog: bad engine for ${m.id}`);
    if (!Array.isArray(m.files) || m.files.length === 0) throw new Error(`catalog: no files for ${m.id}`);
    for (const f of m.files) {
      if (!FILE.test(f.name) || !HEX.test(f.sha256) || !Number.isSafeInteger(f.size) || f.size <= 0) {
        throw new Error(`catalog: bad file in ${m.id}`);
      }
      if (!String(f.url).startsWith("https://"))
        throw new Error(`catalog: ${m.id} must be downloaded over https`);
    }
    return /** @type {Model} */ (m);
  });
}

/** @returns {Model[]} */
export function loadCatalog() {
  const path = process.env.VOICE_CATALOG || new URL("../catalog.json", import.meta.url);
  return parseCatalog(readFileSync(path, "utf8"));
}

/** @param {Model} m */
export function modelSize(m) {
  return m.files.reduce((n, f) => n + f.size, 0);
}

/** The memory this container may use: its cgroup limit when lower than the machine's. */
function memoryMb() {
  let bytes = os.totalmem();
  for (const path of ["/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory/memory.limit_in_bytes"]) {
    try {
      const v = Number(readFileSync(path, "utf8").trim());
      if (Number.isFinite(v) && v > 0 && v < bytes) bytes = v;
    } catch {
      // Not under this cgroup version.
    }
  }
  return Math.floor(bytes / (1024 * 1024));
}

/**
 * What this machine offers.
 * @param {number | null} diskFreeMb
 * @returns {Hardware}
 */
export function hardware(diskFreeMb) {
  return {
    arch: os.arch(),
    cores: os.availableParallelism(),
    memory_mb: memoryMb(),
    disk_free_mb: diskFreeMb,
    // Reported only: this build runs on the CPU.
    gpu: existsSync("/dev/nvidia0") || existsSync("/dev/dri/renderD128"),
  };
}

/**
 * Whether a model fits the machine, with the reasons when it does not quite.
 * @param {Model} m
 * @param {Hardware} hw
 * @param {boolean} installed
 * @returns {{ rating: Rating, reasons: string[] }}
 */
export function assess(m, hw, installed) {
  /** @type {string[]} */
  const reasons = [];
  let rating = /** @type {Rating} */ ("suited");
  const lower = (/** @type {Rating} */ r) => {
    if (r === "not_recommended" || (r === "limited" && rating === "suited")) rating = r;
  };
  if (hw.memory_mb < m.ram_mb + 256) {
    reasons.push("memory_low");
    lower("not_recommended");
  } else if (hw.memory_mb < m.ram_mb + 768) {
    // One model works at a time, beside the service and the sound that is read.
    reasons.push("memory_tight");
    lower("limited");
  }
  if (hw.cores < m.cores) {
    reasons.push("cpu_few");
    // Speech to text on too few cores is slower than speaking: not a conversation any more.
    lower(m.kind === "stt" && hw.cores * 2 <= m.cores ? "not_recommended" : "limited");
  }
  if (
    !installed &&
    hw.disk_free_mb !== null &&
    hw.disk_free_mb * 1024 * 1024 < modelSize(m) + 200 * 1024 * 1024
  ) {
    reasons.push("disk_low");
    lower("not_recommended");
  }
  if (hw.arch !== "x64" && hw.arch !== "arm64") {
    reasons.push("arch_untested");
    lower("limited");
  }
  return { rating, reasons };
}
