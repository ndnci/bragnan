"use client";

import { useQuery } from "@tanstack/react-query";
import { useNotify } from "@/components/panels/ui";
import { useOffered } from "./access";
import { requestQuery, useSetRunLimits } from "./api";

/** Whether the request at work gives a quick answer (ADR-0286), and what changes it. */
export interface Hurrying {
  on: boolean;
  set: (on: boolean) => void;
}

/** For the switch of the message box. Null without a request at work, or when an administrator turned this off. */
export function useHurrying(id: string | null, working: boolean): Hurrying | null {
  const offered = useOffered("fast");
  const notify = useNotify();
  const shown = offered && working && id !== null;
  const run = useQuery({ ...requestQuery(id ?? ""), enabled: shown }).data;
  const change = useSetRunLimits();
  if (!shown) return null;
  const asked = change.isPending && change.variables.id === id ? change.variables.change.fast : undefined;
  return {
    on: asked ?? run?.fast === true,
    set: (fast) => change.mutate({ id, change: { fast } }, { onError: notify.error }),
  };
}
