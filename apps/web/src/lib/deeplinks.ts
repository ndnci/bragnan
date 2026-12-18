"use client";

import { useEffect } from "react";
import { openSubject } from "./store";

const UUID = /^[0-9a-f-]{36}$/i;
/** An app id: a reverse domain such as `org.example.weather`. */
const APP_ID = /^[a-z0-9-]+(\.[a-z0-9-]+){1,7}$/;

/**
 * Reads `?task=<id>`, `?automation=<id>`, `?file=<id>` or `?app=<app id>` (links in emails and push
 * notifications) into a subject, and `?subject=<id>` (a subject's digest, ADR-0068) into the inbox
 * subject to open.
 */
export function subjectFromUrl(url: string): { kind: string; id: string } | null {
  const params = new URL(url, "http://local").searchParams;
  for (const kind of ["task", "automation", "file"]) {
    const id = params.get(kind);
    if (id && UUID.test(id)) return { kind, id };
  }
  const inbox = params.get("subject");
  if (inbox && UUID.test(inbox)) return { kind: "inbox_subject", id: inbox };
  const app = params.get("app");
  if (app && app.length <= 200 && APP_ID.test(app)) return { kind: "app", id: app };
  return null;
}

/**
 * Opens what a link points to once the user is signed in: on load (the link was opened in a new
 * tab) and when the service worker hands over a notification click to an open tab.
 */
export function useDeepLinks(ready: boolean) {
  useEffect(() => {
    if (!ready) return;
    const subject = subjectFromUrl(window.location.href);
    if (subject) {
      openSubject(subject);
      window.history.replaceState(null, "", window.location.pathname);
    }
    if (!("serviceWorker" in navigator)) return;
    const onMessage = (e: MessageEvent) => {
      const data = e.data as { type?: string; url?: string } | null;
      if (data?.type === "bragnan:open" && typeof data.url === "string") {
        openSubject(subjectFromUrl(data.url));
      }
    };
    navigator.serviceWorker.addEventListener("message", onMessage);
    return () => navigator.serviceWorker.removeEventListener("message", onMessage);
  }, [ready]);
}
