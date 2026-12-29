"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useNotify } from "@/components/panels/ui";
import { api } from "./api";
import { TOPIC } from "./board";
import { confirmAction } from "./confirm";
import { HOME } from "./routes";
import { useUi } from "./store";
import { saidHere } from "./errors";

type Topic = Schemas["TopicRequests"];

/** What is shown in place of a request of `topic` that goes: the one after it, else the one before. */
export function insteadOf(topic: Topic | undefined, run: string): Topic["requests"][number] | null {
  const at = topic?.requests.findIndex((r) => r.run_id === run) ?? -1;
  if (!topic || at < 0) return null;
  return topic.requests[at + 1] ?? topic.requests[at - 1] ?? null;
}

/** Deletes a request with its answer once the person has confirmed it; its neighbours stay where they are. */
export function useDeleteRequest(run: string) {
  const t = useTranslations("message");
  const notify = useNotify();
  const qc = useQueryClient();
  const remove = useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/runs/{id}", { params: { path: { id: run } } })),
    onSuccess: () => {
      const { home, heldTopic, openRequest, go, forgetRequest } = useUi.getState();
      if (home.request === run) {
        const to = insteadOf(qc.getQueryData<Topic>([...TOPIC, run]), run);
        if (to) {
          openRequest(
            { id: to.run_id, question: to.question, conversationId: to.conversation_id },
            !!home.answer,
          );
        } else {
          go(HOME, { replace: true });
          if (heldTopic) useUi.getState().holdTopic(null);
        }
      }
      forgetRequest(run);
      void qc.invalidateQueries({ queryKey: ["runs"] });
      notify.saved(t("deleted"));
    },
    onError: (e) => {
      if (!(e instanceof ApiError && e.code === "conflict")) return notify.error(e);
      saidHere(e);
      notify.warn(t("working"));
    },
  });
  return async () => {
    if (await confirmAction({ title: t("sure"), message: t("about"), confirmLabel: t("delete") }))
      remove.mutate();
  };
}
