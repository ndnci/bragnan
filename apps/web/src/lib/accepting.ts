"use client";

import { useQuery } from "@tanstack/react-query";
import { useNotify } from "@/components/panels/ui";
import { useOffered } from "./access";
import { requestQuery, useSetAcceptAll } from "./api";
import type { ShownRequest } from "./store";

/** Whether what is done in the conversation on screen is accepted beforehand (ADR-0283). */
export interface Accepting {
  on: boolean;
  /** It cannot be here: others write in this conversation. */
  shared: boolean;
  set: (on: boolean) => void;
}

/**
 * The conversation of a request, for the switch of its message box and the card that asks. Null without a request, or
 * when an administrator turned this off.
 */
export function useAccepting(run: Pick<ShownRequest, "id" | "acceptAll"> | null): Accepting | null {
  const offered = useOffered("accept_all");
  const notify = useNotify();
  // It may have been changed from another request of the conversation, or another device: read again when it comes on
  // screen, and at each word of the stream about it (`runStream.ts`).
  const kept = useQuery({
    ...requestQuery(run?.id ?? ""),
    enabled: offered && run !== null,
    staleTime: 0,
  }).data;
  const change = useSetAcceptAll();
  if (!offered || !run) return null;
  const asked = change.isPending && change.variables.id === run.id ? change.variables.accept_all : undefined;
  return {
    on: asked ?? (kept ? kept.accept_all === true : run.acceptAll === true),
    shared: kept?.accept_all === null,
    set: (on) => change.mutate({ id: run.id, accept_all: on }, { onError: notify.error }),
  };
}
