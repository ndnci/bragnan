"use client";

import { useQueryClient, type QueryClient, type QueryKey } from "@tanstack/react-query";
import { useEffect } from "react";
import { EVERYDAY } from "@/components/panels/everyday";
import type { RecentRequest } from "../api";
import { CARDS } from "../board";
import { registration } from "../push";
import { inboxKeys, keys, providerKeys } from "../queryKeys";
import { writing } from "../writing";
import { copies, FETCHED, isCut, keeps, setOffered, useOffline } from "./device";
import { keepShell } from "./shell";

/** What the home screen shows first: from the copies, until the server has answered. */
const FIRST: [QueryKey, string][] = [
  [keys.me, "/api/v1/me"],
  [keys.setup, "/api/v1/setup/status"],
  [providerKeys.list, "/api/v1/providers"],
  [providerKeys.catalog, "/api/v1/providers/catalog"],
  [inboxKeys.count, "/api/v1/notifications/count"],
  [CARDS, "/api/v1/runs/board"],
];

async function showFirst(qc: QueryClient) {
  await Promise.all(
    FIRST.map(async ([key, address]) => {
      const copy = await copies.read(address);
      // The server was faster, or it was in the page.
      if (copy && qc.getQueryData(key) === undefined) qc.setQueryData(key, copy.body, { updatedAt: copy.at });
    }),
  );
}

/** What the person did not open on this device, and would look for on a train. The screens ask for the same addresses. */
const LISTS = [
  "/api/v1/tasks?place=all&review=false&status=todo%2Cin_progress&sort=priority",
  "/api/v1/tasks?place=all&review=true&status=todo%2Cin_progress",
  "/api/v1/task-lists?archived=false",
  "/api/v1/task-labels",
  "/api/v1/runs/topics?limit=1",
  "/api/v1/runs/topics?sort=last_asked&ascending=false&offset=0&limit=50",
  "/api/v1/subjects",
  "/api/v1/notifications?limit=50",
  "/api/v1/goals",
  "/api/v1/automations",
  "/api/v1/runs/recent?limit=20",
];
const LATEST = 20;
/** Once the app is at rest, and not more often than this. */
const REST_MS = 6_000;
const AGAIN_MS = 3_600_000;
/** Between two reads: nobody waits for them, the server has others to serve. */
const PACE_MS = 150;

const read = async (address: string) => {
  await new Promise((done) => setTimeout(done, PACE_MS));
  return copies.fetch(new Request(new URL(address, window.location.origin)));
};

/** Reads ahead the lists and the latest answers. Ends at the first failure: the next opening tries again. */
async function readAhead(signal: AbortSignal) {
  // A page the server made has these inside it: the app never asked for them, and could not open without them.
  for (const [, address] of FIRST) {
    if (signal.aborted || isCut()) return;
    if (!(await copies.read(address))) await read(address);
  }
  if (Date.now() - Number(localStorage.getItem(FETCHED) ?? 0) < AGAIN_MS) return;
  localStorage.setItem(FETCHED, String(Date.now()));
  let latest: RecentRequest[] = [];
  for (const address of LISTS) {
    if (signal.aborted || isCut()) return;
    const answer = await read(address);
    if (address.includes("/recent") && answer.ok) latest = (await answer.json()) as typeof latest;
  }
  for (const { run_id: id } of latest.slice(0, LATEST)) {
    const at = `/api/v1/runs/${id}`;
    if (signal.aborted || isCut()) return;
    if (await copies.read(`${at}/answer`)) continue;
    // The request before what is beside it: its copy says that it is not private.
    for (const address of [at, `${at}/answer`, `${at}/topic`])
      if (!(await read(address)).ok && address === at) break;
  }
}

/** The screens people look at without a connection: loaded once, their files are kept by the service worker. */
const everyday = () => Promise.all(Object.values(EVERYDAY).map((load) => load()));

/**
 * Has this device open the app by itself the next time (ADR-0245): shows what it kept until the server answers, then
 * keeps today's page, its files and the latest of the person's data. Nothing at all on a device that does not keep them.
 */
export function useOfflineCopy({
  signedIn,
  offered,
  locale,
}: {
  signedIn: boolean;
  /** Whether this instance lets devices keep anything. */
  offered: boolean;
  locale: string;
}) {
  const qc = useQueryClient();
  const changes = useOffline((s) => s.changes);
  useEffect(() => {
    if (keeps()) void showFirst(qc);
  }, [qc]);
  useEffect(() => {
    if (signedIn) void setOffered(offered);
  }, [signedIn, offered]);
  useEffect(() => {
    if (!signedIn || !keeps() || process.env.NODE_ENV !== "production") return;
    const left = new AbortController();
    const began = Date.now();
    const timer = window.setTimeout(() => {
      void (async () => {
        if (isCut()) return;
        await registration();
        await navigator.serviceWorker.ready;
        const renewed = await keepShell();
        // It opened on the page of the version before: the new one takes its place while nobody has begun.
        if (renewed && !left.signal.aborted && Date.now() - began < 3 * REST_MS && !writing())
          return window.location.reload();
        await everyday();
        await copies.trim();
        await readAhead(left.signal);
      })().catch(() => undefined);
    }, REST_MS);
    return () => {
      left.abort();
      window.clearTimeout(timer);
    };
  }, [signedIn, locale, changes]);
}
