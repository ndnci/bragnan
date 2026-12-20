import { useQuery } from "@tanstack/react-query";

/** What a license allows, as `packages/reference/licenses.json` sorts them. */
export const LICENSE_KINDS = [
  "permissive",
  "public_domain",
  "weak_copyleft",
  "copyleft",
  "non_commercial",
  "restricted",
] as const;
export type LicenseKind = (typeof LICENSE_KINDS)[number];

export type License = { id: string; name: string; kind: LicenseKind; old?: boolean };

/** What most people choose, with a sentence of its own in the catalogs (`licenses.of`). */
export const COMMON_LICENSES = {
  "CC-BY-4.0": "by",
  "CC-BY-SA-4.0": "bySa",
  "CC-BY-NC-4.0": "byNc",
  "CC-BY-NC-SA-4.0": "byNcSa",
  "CC-BY-ND-4.0": "byNd",
  "CC0-1.0": "zero",
  MIT: "mit",
  "Apache-2.0": "apache",
  "BSD-2-Clause": "bsd2",
  "BSD-3-Clause": "bsd3",
  ISC: "isc",
  "MPL-2.0": "mpl",
  "LGPL-3.0-or-later": "lgpl",
  "GPL-3.0-or-later": "gpl",
  "AGPL-3.0-or-later": "agpl",
  "EUPL-1.2": "eupl",
  Unlicense: "unlicense",
} as const;
export type CommonLicense = (typeof COMMON_LICENSES)[keyof typeof COMMON_LICENSES];

export const commonLicense = (id: string): CommonLicense | undefined =>
  (COMMON_LICENSES as Record<string, CommonLicense>)[id];

/** Every license of the SPDX list. 70 KB that few screens need: read when one does. */
export function useLicenses() {
  return useQuery({
    queryKey: ["licenses"],
    staleTime: Infinity,
    queryFn: async () => (await import("@bragnan/reference/licenses.json")).default.licenses as License[],
  });
}

/** The official text of a license. */
export const licenseUrl = (id: string) => `https://spdx.org/licenses/${encodeURIComponent(id)}.html`;
