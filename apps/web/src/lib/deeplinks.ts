"use client";

import { useEffect } from "react";
import { openSubject } from "./store";

/** Reads `?task=<id>` (links in emails and push notifications) into a subject. */
export function subjectFromUrl(url: string): { kind: string; id: string } | null {
  const params = new URL(url, "http://local").searchParams;
  const task = params.get("task");
  if (task && /^[0-9a-f-]{36}$/i.test(task)) return { kind: "task", id: task };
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
