import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, it } from "vitest";

/** A field or a button of the browser that asks for a file, with no way to take one that is in Files already. */
const ASKS = /type="file"|<FileButton\b|<FileInput\b|<Dropzone\b/g;
/** The lists a chooser of its own would be made from. */
const LISTS = /\b(useFiles|useFolders)\(/g;

/** Asks for a file by itself, how many times, and why (AGENTS.md, Files). */
const OWN_WAY: Record<string, [number, string]> = {
  "components/Composer.tsx": [
    1,
    "what goes with a message: the files of Bragnan have their own button beside",
  ],
  "components/LiveFiles.tsx": [
    1,
    "a site asks for a file: the files of Bragnan have their own button beside",
  ],
  "components/explorer/Explorer.tsx": [1, "the explorer itself, where files are sent"],
  "components/files/ChooseFile.tsx": [1, "the chooser itself"],
  "components/panels/WayOutForm.tsx": [1, "the configuration of a VPN holds its keys: never in Files"],
  "components/panels/bank/EuropeanBank.tsx": [1, "the private key of a bank: never in Files"],
  "components/panels/files/DriveBrowser.tsx": [
    1,
    "sends to a drive: copying from Files has its own button beside",
  ],
  "components/panels/vault/Transfer.tsx": [1, "passwords another application exported: never in Files"],
};

/** Reads the list of files or folders, how many times, and why it is not to choose one. */
const READS: Record<string, [number, string]> = {
  "components/explorer/Explorer.tsx": [2, "the explorer itself"],
  "components/explorer/Side.tsx": [2, "the side of the explorer"],
  "components/files/ChooseFile.tsx": [1, "the chooser itself: the name of the folder that is chosen"],
  "components/pages/AlbumTile.tsx": [1, "shows the pictures of a folder on a page"],
  "components/pages/files.tsx": [2, "shows a folder on a page"],
  "components/pages/things.tsx": [1, "shows the latest files on a page"],
  "components/panels/files/Sorting.tsx": [1, "names the folder of each rule"],
};

const src = join(__dirname, "..");
const files = readdirSync(src, { recursive: true, encoding: "utf8" })
  .filter((f) => f.endsWith(".tsx"))
  .map((f) => ({ file: relative(src, join(src, f)), text: readFileSync(join(src, f), "utf8") }));

const count = (what: RegExp) =>
  Object.fromEntries(
    files.flatMap(({ file, text }) => {
      const n = [...text.matchAll(what)].length;
      return n > 0 ? [[file, n] as const] : [];
    }),
  );
const expected = (known: Record<string, [number, string]>) =>
  Object.fromEntries(Object.entries(known).map(([file, [n]]) => [file, n]));

it("lets a file of Bragnan be given wherever one is asked for (GiveFile, ChooseFile)", () => {
  expect(files.length).toBeGreaterThan(50);
  expect(count(ASKS)).toEqual(expected(OWN_WAY));
});

it("chooses a file or a folder in the explorer, never in a list of its own (ChooseFile)", () => {
  expect(count(LISTS)).toEqual(expected(READS));
});
