"use client";

// A message asked again in other words, and the versions of the conversation that come of it (ADR-0199).

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { createContext, useContext } from "react";
import { stillThere } from "@bragnan/client/draft";
import { optionsOf } from "@bragnan/client/requestLimits";
import { unwrap } from "@bragnan/sdk";
import { useNotify } from "@/components/panels/ui";
import { useOffered } from "./access";
import { api, requestQuery } from "./api";
import { TOPIC, topicQuery, useTopic } from "./board";
import type { Private } from "./requestLimits";
import { useUi } from "./store";

const NONE: string[] = [];

/** The requests of each version of a message, the first one first; none when it has only one. */
export function useVersions(runId: string): string[] {
  const shown = useUi((s) => s.home.request);
  const topic = useTopic(shown).data;
  return topic?.requests.find((r) => r.run_id === runId)?.versions ?? NONE;
}

/** Around a conversation of a shared space (ADR-0271): what everybody read is not said in other words afterwards, nor
 *  answered another time. */
export const KeptAsSaid = createContext(false);

/** Whether a message can be asked again in other words here. */
export function useCanEdit(): boolean {
  const kept = useContext(KeptAsSaid);
  return useOffered("edit_messages") && !kept;
}

/** Puts a message back in the composer, with its files and what it was given, to change it (ADR-0199). */
export function useEditMessage(runId: string) {
  const qc = useQueryClient();
  const notify = useNotify();
  const { mutate } = useMutation({
    // Read again: its time or its budget may have been raised while it worked.
    mutationFn: () => qc.fetchQuery({ ...requestQuery(runId), staleTime: 0 }),
    onSuccess: (run) =>
      useUi.getState().setEditing({
        id: runId,
        text: run.question ?? "",
        files: stillThere(run.files),
        options: optionsOf(run),
      }),
    onError: notify.error,
  });
  return () => mutate();
}

/** Whether this message is the one being changed. */
export const useIsEdited = (runId: string) => useUi((s) => s.editing?.id === runId);

/** Goes to another version of a message: what follows is what was asked in it. */
export function useShowVersion() {
  const qc = useQueryClient();
  const notify = useNotify();
  return useMutation({
    mutationFn: async (id: string) => {
      await unwrap(api.POST("/api/v1/runs/{id}/version", { params: { path: { id } } }));
      await qc.invalidateQueries({ queryKey: TOPIC, refetchType: "none" });
      // Read before it is shown: the thread goes from one version to the other at once.
      return Promise.all([qc.fetchQuery(requestQuery(id)), qc.fetchQuery(topicQuery(id))]);
    },
    onSuccess: ([run]) => {
      useUi.getState().openRequest(
        {
          id: run.id,
          question: run.question ?? "",
          conversationId: run.conversation_id,
          private: run.private as Private | null | undefined,
        },
        !!useUi.getState().home.answer,
      );
    },
    onError: notify.error,
  });
}
