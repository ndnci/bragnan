// Writes packages/reference/licenses.json again: every license SPDX lists, its official name and
// what it allows. Run it when SPDX adds licenses: node scripts/licenses.mjs
//
// Names, ids and exceptions: the SPDX license list (https://spdx.org/licenses/).
// Kinds: the categories of ScanCode LicenseDB (https://scancode-licensedb.aboutcode.org/, nexB,
// CC-BY-4.0), brought down to the six that matter to someone who picks one.
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { format } from "prettier";

const SPDX = "https://raw.githubusercontent.com/spdx/license-list-data/main/json";
const SCANCODE = "https://scancode-licensedb.aboutcode.org/index.json";
const out = join(dirname(fileURLToPath(import.meta.url)), "../packages/reference/licenses.json");

const KINDS = {
  Permissive: "permissive",
  "Public Domain": "public_domain",
  "Copyleft Limited": "weak_copyleft",
  Copyleft: "copyleft",
  "Non-Commercial": "non_commercial",
  "Free Restricted": "restricted",
  "Source-available": "restricted",
  "Proprietary Free": "restricted",
  "Unstated License": "restricted",
};

/** Where ScanCode says nothing, or where its category would mislead someone who picks from a list. */
function corrected(id) {
  if (["BSD-3-Clause-pos-unchanged", "HPND-X11", "MIT-kdevelop-ideal", "PDL-Japan-1.0"].includes(id))
    return "permissive";
  if (id === "BaKoMa") return "restricted";
  // Whatever is made from the work, not only its files, stays under the same terms.
  if (id.startsWith("CC-BY-SA-")) return "copyleft";
  // They allow business, only not a competing product.
  if (id.startsWith("FSL-") || id === "SUL-1.0") return "restricted";
  return null;
}

async function read(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.json();
}

const [list, exceptions, scancode] = await Promise.all([
  read(`${SPDX}/licenses.json`),
  read(`${SPDX}/exceptions.json`),
  read(SCANCODE),
]);

const categories = new Map();
for (const l of scancode)
  for (const id of [l.spdx_license_key, ...(l.other_spdx_license_keys ?? [])])
    if (id) categories.set(id, l.category);

const unknown = [];
const licenses = list.licenses
  .map(({ licenseId: id, name, isDeprecatedLicenseId: old }) => {
    const kind = corrected(id) ?? KINDS[categories.get(id)];
    if (!kind && !old) unknown.push(id);
    const title = name.replaceAll(/\s+/g, " ").trim();
    return { id, name: title, kind: kind ?? "restricted", ...(old && { old: true }) };
  })
  .sort((a, b) => a.id.localeCompare(b.id, "en"));
if (unknown.length) throw new Error(`Say what these allow, in corrected(): ${unknown.join(", ")}`);

const file = {
  version: list.licenseListVersion,
  licenses,
  exceptions: exceptions.exceptions.map((e) => e.licenseExceptionId).sort((a, b) => a.localeCompare(b, "en")),
};
// One license a line, so that a change of the list reads well.
const text = JSON.stringify(file).replaceAll("},{", "},\n{");
writeFileSync(out, await format(text, { parser: "json", printWidth: 110 }));
console.log(
  `${licenses.length} licenses, ${exceptions.exceptions.length} exceptions (SPDX ${list.licenseListVersion})`,
);
