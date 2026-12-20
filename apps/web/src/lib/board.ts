"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { news, progressOf, type RequestCard } from "@bragnan/client/cards";
import { unwrap } from "@bragnan/sdk";
import { useEffect, useState } from "react";
import { api } from "./api";
import { stagesOf, type Stage } from "./runSteps";

const CARDS = ["runs", "board"];
const TOPIC = ["runs", "topic"];

/** The cards of the requests (ADR-0094), the topic asked about last first. */
export function useCards() {
  return useQuery({ queryKey: CARDS, queryFn: () => unwrap(api.GET("/api/v1/runs/board")) });
}

/**
 * Keeps the cards up to date while the page is in front: a browser opens few connections to one
 * server, and the pages behind need none. Gives the cards with something new for the person, each
 * time there are some.
 */
export function useLiveCards(enabled: boolean): RequestCard[] {
  const qc = useQueryClient();
  const [told, setTold] = useState<RequestCard[]>([]);
  useEffect(() => {
    if (!enabled) return;
    let source: EventSource | null = null;
    const follow = () => {
      if (document.visibilityState === "hidden") {
        source?.close();
        source = null;
        return;
      }
      if (source) return;
      source = new EventSource("/api/v1/runs/board/stream", { withCredentials: true });
      source.addEventListener("board", (e) => {
        let now: RequestCard[];
        try {
          now = JSON.parse((e as MessageEvent<string>).data) as RequestCard[];
        } catch {
          return;
        }
        const before = qc.getQueryData<RequestCard[]>(CARDS) ?? [];
        qc.setQueryData(CARDS, now);
        const fresh = news(before, now);
        if (fresh.length > 0) setTold(fresh);
        // A request was filed, or asked: what its topic holds changed.
        const filed = (cards: RequestCard[]) => cards.map((c) => [c.id, c.title, c.requests]).join();
        if (filed(before) !== filed(now)) void qc.invalidateQueries({ queryKey: TOPIC });
      });
    };
    follow();
    document.addEventListener("visibilitychange", follow);
    return () => {
      document.removeEventListener("visibilitychange", follow);
      source?.close();
    };
  }, [qc, enabled]);
  return told;
}

/** The topic of a request and what was asked in it, oldest first. */
export function useTopic(runId: string | undefined) {
  return useQuery({
    queryKey: [...TOPIC, runId],
    enabled: !!runId,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/topic", { params: { path: { id: runId! } } })),
  });
}

/** Takes a card away at once; it comes back if the server refuses. */
export function usePutAway() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (card: string) =>
      unwrap(api.DELETE("/api/v1/runs/board/{card}", { params: { path: { card } } })),
    onMutate: async (card) => {
      await qc.cancelQueries({ queryKey: CARDS });
      const before = qc.getQueryData<RequestCard[]>(CARDS);
      qc.setQueryData<RequestCard[]>(CARDS, (cards) => cards?.filter((c) => c.id !== card));
      return { before };
    },
    onError: (_, __, context) => qc.setQueryData(CARDS, context?.before),
  });
}

/** Says that the answer on screen was read: once, when it is over and the page is in front. */
export function useSeen(runId: string, over: boolean) {
  const qc = useQueryClient();
  useEffect(() => {
    if (!over) return;
    const say = () => {
      if (document.visibilityState === "hidden") return;
      document.removeEventListener("visibilitychange", say);
      // Not said (offline): the card stays marked as new, and the next reading says it.
      void api
        .POST("/api/v1/runs/{id}/seen", { params: { path: { id: runId } } })
        .then(() => qc.invalidateQueries({ queryKey: CARDS }))
        .catch(() => undefined);
    };
    document.addEventListener("visibilitychange", say);
    say();
    return () => document.removeEventListener("visibilitychange", say);
  }, [runId, over, qc]);
}

/** The steps of the request a card shows. */
export const cardStages = (card: RequestCard): Stage[] => {
  const progress = progressOf(card);
  return stagesOf({
    ...progress,
    steps: progress.steps.map((s) => ({ ...s, summary: null, subject: null })),
  });
};
