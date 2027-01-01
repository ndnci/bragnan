// The static demo's API in the browser (ADR-0047): `install` answers the app's requests to
// `/api/...` from a recording of a real demo instance, with writes kept until the page reloads.

import { DemoApi, key, type DemoOptions } from "./api";
import { demoEventSource } from "./events";
import type { AccountName, DemoData, DemoEvent } from "./types";
import { demoXhr } from "./xhr";

export { DemoApi, key };
export { isDemoData, suggestions } from "./engine";
export type { ApiDocument } from "./contract";
export type { StartTexts } from "./starts";
export { blocks, pieces } from "./play";
export { daysSince, shiftDates } from "./dates";
export type { AccountName, DemoData, DemoEvent, Recorded, RecordedRun, DemoAccount } from "./types";
export * from "./words";

const ACCOUNT = "bragnan-demo-account";

/** The account the visitor chose (kept for the tab), the one with history by default. */
export function chosenAccount(): AccountName {
  return window.sessionStorage.getItem(ACCOUNT) === "fresh" ? "fresh" : "lived";
}

/** Opens the demo again as the other account; what was changed is gone. */
export function switchAccount(to: AccountName) {
  window.sessionStorage.setItem(ACCOUNT, to);
  window.location.reload();
}

/** Answers the page's API requests from the recording, for the chosen account. */
export function install(data: DemoData, options: DemoOptions): { api: DemoApi; account: AccountName } {
  const account = chosenAccount();
  const api = new DemoApi(data.accounts[account], data.runs, data.recordedAt, {
    cards: account === "lived",
    ...options,
  });
  const ours = (url: URL) =>
    url.origin === window.location.origin &&
    (url.pathname.startsWith("/api/") || url.pathname === "/healthz" || url.pathname === "/readyz");
  const realFetch = window.fetch.bind(window);
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const request = new Request(input, init);
    const url = new URL(request.url);
    if (!ours(url)) return realFetch(input, init);
    const body = request.method === "GET" || request.method === "HEAD" ? null : await request.text();
    return api.handle(request.method, url, body);
  };
  window.EventSource = demoEventSource(api) as unknown as typeof EventSource;
  window.XMLHttpRequest = demoXhr(api, ours);
  document.addEventListener("click", (e) => void download(e, api, ours));
  return { api, account };
}

/** A link to a file of the demo gives what the demo has: the site that hosts it does not have it. */
async function download(e: MouseEvent, api: DemoApi, ours: (url: URL) => boolean) {
  const link = e.target instanceof Element ? e.target.closest<HTMLAnchorElement>("a[download]") : null;
  if (!link || !ours(new URL(link.href))) return;
  e.preventDefault();
  const url = new URL(link.href);
  const content = api.handle("GET", url, null);
  const said = api.handle("GET", new URL(url.pathname.replace(/\/content$/, ""), url), null);
  if (!content.ok || !said.ok) return;
  const { name } = (await said.json()) as { name: string };
  const saved = document.createElement("a");
  saved.href = URL.createObjectURL(await content.blob());
  saved.download = name;
  saved.click();
  setTimeout(() => URL.revokeObjectURL(saved.href), 60_000);
}

export type { DemoOptions };
export type Listener = (e: DemoEvent) => void;
