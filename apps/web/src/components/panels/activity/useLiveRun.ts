"use client";

import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { activityKeys } from "@/lib/api";
import { LiveSource } from "@/lib/liveSource";

const EVENTS = [
  "run.status",
  "step.created",
  "step.updated",
  "plan.updated",
  "approval.requested",
  "approval.resolved",
  "message.created",
  "usage",
];

/**
 * While a run can still change, follows its event stream and refreshes Activity on each event
 * (coalesced). Only reads: the conversation view keeps its own stream.
 */
export function useLiveRun(runId: string | null, live: boolean) {
  const qc = useQueryClient();
  useEffect(() => {
    if (!runId || !live) return;
    const source = new LiveSource(`/api/v1/runs/${runId}/events/stream`, true);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      if (timer) return;
      timer = setTimeout(() => {
        timer = undefined;
        void qc.invalidateQueries({ queryKey: activityKeys.graph(runId) });
        void qc.invalidateQueries({ queryKey: ["activity", "runs"] });
        void qc.invalidateQueries({ queryKey: ["runs", runId, "sources"] });
      }, 400);
    };
    for (const e of EVENTS) source.addEventListener(e, refresh);
    return () => {
      if (timer) clearTimeout(timer);
      source.close();
    };
  }, [qc, runId, live]);
}
