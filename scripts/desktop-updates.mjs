#!/usr/bin/env node
// Signs the files that the desktop app installs by itself, and writes the list it reads (ADR-0143):
//
//   scripts/desktop-updates.mjs 1.2.3 FOLDER [--repository owner/name]
//
// The key is in $TAURI_SIGNING_PRIVATE_KEY: here only, never where the app is built. Each signature is checked
// with the public key that the app carries before anything is published: a key that is not the one of the apps
// people have would leave them without updates, and nobody would know.
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const named = args.indexOf("--repository");
const repository = named < 0 ? process.env.GITHUB_REPOSITORY : args.splice(named, 2)[1];
const [tag = "", folder = ""] = args;
const version = tag.replace(/^v/, "");
if (
  !/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version) ||
  !folder ||
  !/^[\w.-]+\/[\w.-]+$/.test(repository ?? "")
)
  throw new Error("usage: desktop-updates.mjs X.Y.Z FOLDER --repository owner/name");

/** What each installed app looks for, and the file it takes. */
const FILES = {
  "linux-x86_64-appimage": "bragnan-desktop-linux.AppImage",
  "linux-x86_64-deb": "bragnan-desktop-linux.deb",
  "linux-x86_64-rpm": "bragnan-desktop-linux.rpm",
  "windows-x86_64-nsis": "bragnan-desktop-windows-setup.exe",
  "darwin-aarch64": "bragnan-desktop-macos.app.tar.gz",
  "darwin-x86_64": "bragnan-desktop-macos.app.tar.gz",
};

const { updater } = JSON.parse(
  readFileSync(join(root, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"),
).plugins;
/** The second line of a file of minisign, as bytes. */
const second = (text) => Buffer.from(text.split("\n")[1], "base64");
const ours = second(Buffer.from(updater.pubkey, "base64").toString());
const ed25519 = createPublicKey({
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), ours.subarray(10)]),
  format: "der",
  type: "spki",
});

/** Whether `signature` is the one of our key, for this file and this version. */
function isOurs(bytes, signature) {
  const text = Buffer.from(signature, "base64").toString();
  const lines = text.split("\n");
  const one = second(text);
  const comment = lines[2].replace("trusted comment: ", "");
  return (
    one.subarray(0, 2).toString() === "ED" &&
    one.subarray(2, 10).equals(ours.subarray(2, 10)) &&
    verify(null, createHash("blake2b512").update(bytes).digest(), ed25519, one.subarray(10)) &&
    verify(
      null,
      Buffer.concat([one.subarray(10), Buffer.from(comment)]),
      ed25519,
      Buffer.from(lines[3], "base64"),
    ) &&
    comment.split("\t").includes(`version:${version}`)
  );
}

const signed = {};
for (const name of new Set(Object.values(FILES))) {
  const file = resolve(folder, name);
  if (!existsSync(file)) throw new Error(`${name} is missing from ${folder}`);
  execFileSync(
    "pnpm",
    ["--filter", "@bragnan/desktop", "exec", "tauri", "signer", "sign", "--app-version", version, file],
    {
      cwd: root,
      env: { TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "", ...process.env },
      stdio: ["ignore", "ignore", "inherit"],
    },
  );
  signed[name] = readFileSync(`${file}.sig`, "utf8").trim();
  // It is in the list: the release does not need it twice.
  rmSync(`${file}.sig`);
  if (!isOurs(readFileSync(file), signed[name]))
    throw new Error(`the signature of ${name} is not the one that the app expects: is this the right key?`);
}

const platforms = Object.fromEntries(
  Object.entries(FILES).map(([system, name]) => [
    system,
    {
      url: `https://github.com/${repository}/releases/download/v${version}/${name}`,
      signature: signed[name],
    },
  ]),
);
writeFileSync(
  join(folder, "bragnan-desktop-updates.json"),
  `${JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2)}\n`,
);
console.log(`desktop updates: ${Object.keys(signed).length} files signed for ${version}`);
