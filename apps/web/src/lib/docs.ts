// The documentation, beside the demo when it is published there (ADR-0047), online otherwise.
const DOCS = process.env.NEXT_PUBLIC_BRAGNAN_DOCS_URL || "https://docs.bragnan.com";

/**
 * The address of a page named by its file, such as `docs/operations/oauth#google`. Pages and their
 * headings are checked by `scripts/check-app-links.mjs`.
 */
export function docsUrl(page: `docs/${string}`): string {
  return `${DOCS.replace(/\/+$/, "")}/${page.slice("docs/".length)}`;
}
