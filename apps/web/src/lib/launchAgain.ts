"use client";

import { ApiError } from "@bragnan/sdk";
import { stillThere } from "@bragnan/client/draft";
import { useQueryClient } from "@tanstack/react-query";
import { choicePlace } from "@/components/composer/ModelPicker";
import { useCurrentWorkspace } from "@/components/WorkspaceIcon";
import { modelChoiceKeys, requestQuery, useRetryRun } from "./api";
import type { Private } from "./requestLimits";
import { forgetOne } from "./runsOver";
import { useUi, type ShownRequest } from "./store";
import { useSaysFailure } from "./useSend";

/** The request to show once it is launched; `same`: it is still that one, followed from its start. */
interface Launched {
  request: ShownRequest;
  same: boolean;
}

/**
 * Launches a request again, with nothing sent a second time: one that failed or was stopped goes on with what it had
 * found, and one that is over is answered `anew`, its first answer beside the new one (ADR-0199).
 */
export function useLaunchAgain() {
  const qc = useQueryClient();
  const retry = useRetryRun();
  const fail = useSaysFailure();
  const place = choicePlace(useCurrentWorkspace());

  /** Nothing when it did not leave, which is said. */
  const launch = async (id: string, anew: boolean): Promise<Launched | undefined> => {
    // A model chosen for the message to come goes with it (ADR-0076).
    const chosen = useUi.getState().nextModel;
    try {
      const { id: now } = await retry.mutateAsync({
        id,
        anew,
        model: chosen ? { provider_id: chosen.provider_id, model: chosen.model } : undefined,
        workspace_id: place ?? undefined,
      });
      if (chosen) useUi.getState().setNextModel(null);
      forgetOne(now);
      const run = await qc.fetchQuery({ ...requestQuery(now), staleTime: 0 });
      return {
        same: now === id,
        request: {
          id: now,
          question: run.question ?? "",
          files: stillThere(run.files).map((f) => f.name),
          conversationId: run.conversation_id,
          private: run.private as Private | null | undefined,
          acceptAll: run.accept_all === true,
          fresh: true,
          ...(now !== id && { edits: id }),
        },
      };
    } catch (e) {
      fail(e);
      if (e instanceof ApiError && e.fields.some((f) => f.field === "model" || f.field === "kept_model"))
        void qc.invalidateQueries({ queryKey: modelChoiceKeys.all });
      return undefined;
    }
  };

  return { launch, launching: retry.isPending };
}
