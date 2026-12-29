"use client";

import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CARDS_AT_MOST,
  CARDS_AT_ONCE,
  isOver,
  joined,
  news,
  progressOf,
  type RequestCard,
} from "@bragnan/client/cards";
import { changesOf } from "@bragnan/client/changes";
import { unwrap } from "@bragnan/sdk";
import { useEffect, useState } from "react";
import { api } from "./api";
import { readAgain } from "./changes";
import { LiveSource } from "./liveSource";
import { forgetOne } from "./runsOver";
import { stagesOf, type Stage } from "./runSteps";

export const CARDS = ["runs", "board"];
export const TOPIC = ["runs", "topic"];

/** The cards of the requests (ADR-0094), the topic asked about last first. */
export function useCards() {
  return useQuery({ queryKey: CARDS, queryFn: () => unwrap(api.GET("/api/v1/runs/board")) });
}

/**
 * The cards and, as the person goes down their list, those after them: read again as a whole, so that none is
 * missed when the first ones change meanwhile.
 */
export function useCardsDown() {
  const first = useCards().data ?? [];
  const [pages, setPages] = useState(0);
  const before = first.filter(isOver).at(-1)?.asked_at;
  const limit = pages * CARDS_AT_ONCE;
  const older = useQuery({
    queryKey: [...CARDS, "older", before, limit],
    enabled: limit > 0 && !!before,
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.GET("/api/v1/runs/board", { params: { query: { before, limit } } })),
  });
  const rest = limit > 0 ? (older.data ?? []) : [];
  const more =
    limit === 0
      ? !!before && first.length >= CARDS_AT_ONCE
      : older.isPlaceholderData || (rest.length >= limit && limit < CARDS_AT_MOST);
  return {
    cards: joined(first, rest),
    more,
    next: () => !older.isFetching && setPages((n) => n + 1),
  };
}

const OVER = new Set<string>(["succeeded", "failed", "cancelled"]);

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
    let source: LiveSource | null = null;
    /** It was connected before: what changed meanwhile was not heard. */
    let before = false;
    const follow = () => {
      if (document.visibilityState === "hidden") {
        source?.close();
        source = null;
        return;
      }
      if (source) return;
      source = new LiveSource("/api/v1/runs/board/stream");
      source.addEventListener("open", () => {
        if (before) readAgain(qc);
        before = true;
      });
      source.addEventListener("changed", (e) => readAgain(qc, changesOf((e as MessageEvent<string>).data)));
      source.addEventListener("board", (e) => {
        let now: RequestCard[];
        try {
          now = JSON.parse((e as MessageEvent<string>).data) as RequestCard[];
        } catch {
          return;
        }
        const were = qc.getQueryData<RequestCard[]>(CARDS) ?? [];
        qc.setQueryData(CARDS, now);
        // Taken up again, here or on another device: what was read of it is not its end any more.
        for (const c of now) if (!OVER.has(c.status)) forgetOne(c.run_id);
        const fresh = news(were, now);
        if (fresh.length > 0) setTold(fresh);
        // A request was filed, or asked: what its topic holds changed.
        const filed = (cards: RequestCard[]) => cards.map((c) => [c.id, c.title, c.requests]).join();
        if (filed(were) !== filed(now)) void qc.invalidateQueries({ queryKey: TOPIC });
        void qc.invalidateQueries({ queryKey: ["runs", "topics"] });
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

export const topicQuery = (runId: string | undefined) => ({
  queryKey: [...TOPIC, runId],
  retry: false,
  queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/topic", { params: { path: { id: runId! } } })),
});

/** The topic of a request and what was asked in it, oldest first. */
export function useTopic(runId: string | undefined) {
  return useQuery({ ...topicQuery(runId), enabled: !!runId });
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
    onSettled: () => qc.invalidateQueries({ queryKey: [...CARDS, "older"] }),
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
