"use client";

import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import { useCurrentWorkspace } from "@/components/WorkspaceIcon";
import { useOffered } from "./access";
import { api } from "./api";

/** Conversations of a shared space (ADR-0271, `crates/agent/src/threads.rs`). */
export type SpaceThread = Schemas["SpaceThread"];
export type Said = Schemas["SpaceThreadSaid"];
export type SpaceAutomation = Schemas["SpaceAutomation"];

export const threadKeys = {
  all: ["threads"] as const,
  list: (space: string) => ["threads", "list", space] as const,
  lists: ["threads", "list"] as const,
  automations: (space: string) => ["threads", "list", space, "automations"] as const,
  one: (id: string) => ["threads", "one", id] as const,
};

export function useSpaceThreads(space: string, enabled = true) {
  return useQuery({
    queryKey: threadKeys.list(space),
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/workspaces/{id}/threads", { params: { path: { id: space } } })),
  });
}

/** The automations that answer everybody in a space. */
export function useSpaceAutomations(space: string) {
  return useQuery({
    queryKey: threadKeys.automations(space),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/automations", { params: { path: { id: space } } })),
  });
}

/** What was said in one, the last of it first; what comes before is asked for. */
export function useSpaceThread(id: string) {
  return useInfiniteQuery({
    queryKey: threadKeys.one(id),
    refetchInterval: LIVE_REREAD_MS,
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(api.GET("/api/v1/threads/{id}", { params: { path: { id }, query: { before: pageParam } } })),
    getNextPageParam: (page) => (page.more ? page.said[0]?.asked_at : undefined),
  });
}

function useThreadMutation<TVars>(fn: (v: TVars) => Promise<unknown>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSettled: () => qc.invalidateQueries({ queryKey: threadKeys.all }),
  });
}

export const useRenameThread = (id: string) =>
  useThreadMutation((title: string) =>
    unwrap(api.PATCH("/api/v1/threads/{id}", { params: { path: { id } }, body: { title } })),
  );

/** Read up to now, or told of what is written in it from now on. */
export const useMarkThread = (id: string) =>
  useThreadMutation((body: { seen?: boolean; told?: boolean }) =>
    unwrap(
      api.PUT("/api/v1/threads/{id}/mark", { params: { path: { id } }, body: { seen: false, ...body } }),
    ),
  );

export const useDeleteThread = (id: string) =>
  useThreadMutation(() => unwrap(api.DELETE("/api/v1/threads/{id}", { params: { path: { id } } })));

export const usePauseSpaceAutomation = (space: string) =>
  useThreadMutation((automation: string) =>
    unwrap(
      api.POST("/api/v1/workspaces/{id}/automations/{automation_id}/pause", {
        params: { path: { id: space, automation_id: automation } },
      }),
    ),
  );

/** Told of what one of them answers, or no longer: for this person alone. */
export const useTellOfAutomation = (space: string) =>
  useThreadMutation(({ id, told }: { id: string; told: boolean }) =>
    unwrap(
      api.PUT("/api/v1/workspaces/{id}/automations/{automation_id}/told", {
        params: { path: { id: space, automation_id: id } },
        body: { told },
      }),
    ),
  );

/** Told in this person's morning brief, or alone (ADR-0274): the other members keep what they chose. */
export const useSpaceAutomationInBrief = (space: string) =>
  useThreadMutation(({ id, told }: { id: string; told: boolean }) =>
    unwrap(
      api.PUT("/api/v1/workspaces/{id}/automations/{automation_id}/in-brief", {
        params: { path: { id: space, automation_id: id } },
        body: { in_brief: told },
      }),
    ),
  );

/** The shared space open on this device, when the person may write to Bragnan there for everybody in it. */
export function useWritableSpace() {
  const offered = useOffered("space_threads");
  const open = useCurrentWorkspace();
  return offered && open && open.kind !== "personal" && open.role !== "viewer" ? open : null;
}

// For whom the message box of the home screen writes while a shared space is open: the person alone, until they say otherwise
// for that space on this device.
const KEY = "bragnan.audience";
const listeners = new Set<() => void>();
/** The choice lasts until the page is left when the device keeps nothing. */
let unkept: string | null = null;

function read(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return unkept;
  }
}

export function writeFor(space: string | null) {
  unkept = space;
  try {
    if (space) localStorage.setItem(KEY, space);
    else localStorage.removeItem(KEY);
  } catch {
    /* kept above */
  }
  for (const l of listeners) l();
}

/** Whether what is written on the home screen goes to everybody in this space. */
export function useWritesFor(space: string | undefined): boolean {
  const chosen = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    read,
    () => null,
  );
  return space !== undefined && chosen === space;
}
