// The static demo's API in the browser (ADR-0047): `install` answers the app's requests to
// `/api/...` from a recording of a real demo instance, with writes kept until the page reloads.

import { DemoApi, key, type DemoOptions } from "./api";
import { demoEventSource } from "./events";
import type { AccountName, DemoData, DemoEvent } from "./types";
import { demoXhr } from "./xhr";

export { DemoApi, key };
export type { ApiDocument } from "./contract";
export { blocks, pieces } from "./events";
export { daysSince, shiftDates } from "./dates";
export type { AccountName, DemoData, DemoEvent, Recorded, RecordedRun, DemoAccount } from "./types";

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

/** The recorded requests the demo can answer. */
export function suggestions(data: DemoData): string[] {
  return data.runs.map((r) => r.request);
}

export function isDemoData(v: unknown): v is DemoData {
  const d = v as Partial<DemoData> | null;
  return (
    !!d &&
    d.version === 1 &&
    typeof d.recordedAt === "string" &&
    !!d.accounts?.fresh?.responses &&
    !!d.accounts.lived?.responses &&
    Array.isArray(d.runs)
  );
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
  return { api, account };
}

export type { DemoOptions };
export type Listener = (e: DemoEvent) => void;
