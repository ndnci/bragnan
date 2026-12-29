/**
 * The page of the app and its files, kept by the browser so that it opens at once, with or without a connection
 * (ADR-0245). The service worker (public/sw.js) answers with them; this side decides what is there. The page kept holds
 * nothing of the person: their data comes from the copies.
 */

/** The same names as in public/sw.js. */
export const SHELL = "bragnan-shell";
export const FILES = "bragnan-files";
/** Asks the server for the page without anything of the person in it: app/(home)/layout.tsx. */
export const SHELL_HEADER = "x-bragnan-shell";
const PAGE = "/";

/** The files of the app that a page names, in order, once each. They have another name when they change. */
export function filesOf(html: string): string[] {
  return [...new Set(html.match(/\/_next\/static\/[\w./~%()[\]@-]+\.(?:js|css|woff2)/g) ?? [])].sort();
}

/** The files this page has loaded so far. */
const loaded = () =>
  performance
    .getEntriesByType("resource")
    .map((entry) => new URL(entry.name))
    .filter((url) => url.origin === window.location.origin && url.pathname.startsWith("/_next/static/"))
    .map((url) => url.pathname);

export async function dropShell() {
  if (!("caches" in window)) return;
  await Promise.all([caches.delete(SHELL), caches.delete(FILES)]).catch(() => undefined);
}

/**
 * Keeps today's page and its files. True when the page kept before was that of another version: the one on screen
 * is then the old one.
 */
export async function keepShell(): Promise<boolean> {
  let page: Response;
  try {
    page = await fetch(PAGE, { headers: { [SHELL_HEADER]: "1" }, cache: "no-store", redirect: "manual" });
  } catch {
    // No connection: what is kept stays.
    return false;
  }
  if (page.status >= 500) return false;
  // Signed out, or another address is the right one now: it has to be read from the server again.
  if (!page.ok || !page.headers.get("content-type")?.includes("text/html")) {
    await dropShell();
    return false;
  }
  const now = filesOf(await page.clone().text());
  const [shell, files] = await Promise.all([caches.open(SHELL), caches.open(FILES)]);
  const before = await shell.match(PAGE);
  const renewed = !!before && filesOf(await before.text()).join() !== now.join();
  if (renewed) for (const old of await files.keys()) await files.delete(old);
  for (const file of new Set([...now, ...(renewed ? [] : loaded())])) {
    if (await files.match(file)) continue;
    // The browser has most of them already. One that is missing is read when it is needed.
    const answer = await fetch(file).catch(() => null);
    if (answer?.ok) await files.put(file, answer);
  }
  // Last: a page without its files would not open.
  await shell.put(PAGE, page);
  return renewed;
}
