"use client";

import { unwrap } from "@bragnan/sdk";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { api, useInboxCount } from "./api";
import { inboxKeys } from "./queryKeys";
import type { Route } from "./routes";
import { useUi } from "./store";

/** What a notification is about, as the server writes it. */
export interface Subject {
  kind: string;
  id?: string;
}

/** What a place shows, as a notification about it would name it: `openSubject`, the other way round. */
export function subjectOf(route: Route): Subject | null {
  switch (route.panel) {
    case null:
      if (route.request) return { kind: "run", id: route.request };
      return typeof route.pages === "string" ? { kind: "page", id: route.pages } : null;
    case "tasks":
      return route.task ? { kind: "task", id: route.task } : null;
    case "spaces":
      return route.thread ? { kind: "thread", id: route.thread } : null;
    case "tables":
      return route.table ? { kind: "table", id: route.table } : null;
    case "memory":
      return route.tab === "people" && route.id ? { kind: "person", id: route.id } : null;
    case "automations":
      return route.automation ? { kind: "automation", id: route.automation } : null;
    case "files":
      return route.file ? { kind: "file", id: route.file } : null;
    case "apps":
      if (route.app) return { kind: "app", id: route.app };
      return route.draft ? { kind: "app_draft", id: route.draft } : null;
    case "skills":
      if (route.view === "catalog" && route.entry) return { kind: "catalog_skill", id: route.entry };
      return route.skill ? { kind: "skill", id: route.skill } : null;
    case "home":
      return route.home ? { kind: "home", id: route.home } : null;
    case "health":
      return { kind: "health" };
    case "account":
    case "admin":
      if (route.section !== "training") return { kind: "settings", id: route.section };
      if (route.entry) return { kind: route.view === "robots" ? "robot" : "teaching", id: route.entry };
      return route.view ? { kind: "training", id: route.view } : null;
    default:
      return null;
  }
}

/** Tells the server that this was opened, and shows what is left in the inbox. */
export async function tellSeen(subject: Subject): Promise<boolean> {
  const { updated } = await unwrap(api.POST("/api/v1/notifications/seen", { body: subject }));
  return updated > 0;
}

/**
 * What the person has on screen, however they came there, needs no notification any more: neither the
 * ones there were, nor the one that comes while they look. Nothing is asked while nothing is unread.
 */
export function useSeen() {
  const qc = useQueryClient();
  // The route is read, not what it is about: a new object at each reading would draw the page without end.
  const route = useUi((s) => s.route);
  const unread = useInboxCount().data?.unread ?? 0;
  const { kind, id } = subjectOf(route) ?? {};
  useEffect(() => {
    if (!kind || unread === 0) return;
    const tell = () => {
      if (document.visibilityState !== "visible") return;
      document.removeEventListener("visibilitychange", tell);
      // Read later, when they open it again: nothing here is worth an error on screen.
      tellSeen({ kind, id })
        .then((some) => {
          if (some) void qc.invalidateQueries({ queryKey: inboxKeys.all });
        })
        .catch(() => undefined);
    };
    tell();
    document.addEventListener("visibilitychange", tell);
    return () => document.removeEventListener("visibilitychange", tell);
  }, [kind, id, unread, qc]);
}
