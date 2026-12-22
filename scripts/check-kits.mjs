#!/usr/bin/env node
// Checks that the packages of every science kit (kits/kits.json) go together, on both processors:
// the solver of the workshop's image answers for each kit, and nothing is installed.
//
//   node scripts/check-kits.mjs [kit...]
//
// MICROMAMBA names the program; without it, the version of the workshop's image is downloaded, and
// checked against the same digest. A kit fixes its packages and not the ones they depend on: a kit
// that went together can stop doing so.
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const AT_ONCE = 3;
/** A download further than this from the one the catalog shows is worth a word. */
const DRIFT = 0.15;

const { kits } = JSON.parse(readFileSync(join(root, "kits/kits.json"), "utf8"));
const wanted = process.argv.slice(2);
const unknown = wanted.filter((id) => !kits.some((k) => k.id === id));
if (unknown.length > 0) {
  console.error(`No kit named ${unknown.join(", ")}.`);
  process.exit(64);
}

const work = mkdtempSync(join(tmpdir(), "bragnan-check-kits-"));
process.on("exit", () => rmSync(work, { recursive: true, force: true }));

async function micromamba() {
  if (process.env.MICROMAMBA) return process.env.MICROMAMBA;
  const image = readFileSync(join(root, "deploy/docker/sandbox-workshop.Dockerfile"), "utf8");
  const arch = process.arch === "arm64" ? "aarch64" : "64";
  const version = /ARG MICROMAMBA_VERSION=(\S+)/.exec(image)?.[1];
  const digest = new RegExp(`mamba_arch=${arch};[^)]*?mamba_sum=(\\w+)`).exec(image)?.[1];
  if (!version || !digest) throw new Error("The workshop's Dockerfile no longer names micromamba.");
  const res = await fetch(
    `https://github.com/mamba-org/micromamba-releases/releases/download/${version}/micromamba-linux-${arch}`,
  );
  if (!res.ok) throw new Error(`micromamba could not be downloaded: ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  if (createHash("sha256").update(bytes).digest("hex") !== digest)
    throw new Error("The micromamba that was downloaded is not the one of the workshop's image.");
  const path = join(work, "micromamba");
  writeFileSync(path, bytes);
  chmodSync(path, 0o755);
  return path;
}

function solve(program, kit, platform) {
  const args = ["create", "--dry-run", "--yes", "--json", "--override-channels"];
  args.push("--prefix", join(work, `${kit.id}-${platform}`), "--platform", `linux-${platform}`);
  for (const channel of kit.channels) args.push("--channel", channel);
  const env = {
    PATH: process.env.PATH,
    HOME: work,
    MAMBA_ROOT_PREFIX: join(work, "root"),
    // What a workshop has: Debian's C library, and no graphics card.
    CONDA_OVERRIDE_GLIBC: "2.41",
    CONDA_OVERRIDE_CUDA: "",
  };
  return new Promise((done) => {
    execFile(
      program,
      [...args, ...kit.packages],
      { env, maxBuffer: 256 << 20, timeout: 600_000 },
      (error, stdout, stderr) => {
        let answer = {};
        try {
          answer = JSON.parse(stdout);
        } catch {
          // Reported below, with what it wrote.
        }
        const packages = answer.actions?.FETCH ?? answer.actions?.LINK ?? [];
        const bytes = packages.reduce((sum, p) => sum + (p.size ?? 0), 0);
        done({
          ok: !error && answer.success !== false && packages.length > 0,
          megabytes: Math.round(bytes / 2 ** 20),
          why: answer.solver_problems?.join("\n") || stderr.trim() || stdout.trim(),
        });
      },
    );
  });
}

const program = await micromamba();
const queue = kits
  .filter((k) => wanted.length === 0 || wanted.includes(k.id))
  .flatMap((kit) => kit.platforms.map((p) => ({ kit, platform: p === "x86_64" ? "64" : p })));
let failed = 0;

async function check({ kit, platform }) {
  const { ok, megabytes, why } = await solve(program, kit, platform);
  const name = `${kit.id} (${platform === "64" ? "x86_64" : platform})`;
  if (!ok) {
    failed += 1;
    console.error(`✗ ${name}: its packages do not go together.\n${why.slice(-2000)}`);
    return;
  }
  const far =
    platform === "64" && Math.abs(megabytes - kit.download_mb) > kit.download_mb * DRIFT
      ? `, where the catalog says ${kit.download_mb}`
      : "";
  console.log(`✓ ${name}: ${megabytes} MB to download${far}`);
}

// The first one alone: it downloads the lists of packages that the others read.
await check(queue.shift());
await Promise.all(
  Array.from({ length: AT_ONCE }, async () => {
    while (queue.length > 0) await check(queue.shift());
  }),
);
if (failed > 0) {
  console.error(`${failed} to fix in kits/kits.json.`);
  process.exit(1);
}
