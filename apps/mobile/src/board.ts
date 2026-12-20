/** The cards of the requests (ADR-0094) and what is asked of the instance about them. */
import { useEffect, useState } from "react";
import { AppState } from "react-native";
import { useIsFocused } from "expo-router";
import { fetch as streamingFetch } from "expo/fetch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { unwrap } from "@bragnan/sdk";
import { follow, type StreamingFetch } from "@bragnan/client";
import type { RequestCard } from "@bragnan/client/cards";
import { useApi, useApp } from "./state";

/** Whether the person has this screen in front of them. */
export function useInFront(): boolean {
  const focused = useIsFocused();
  const [active, setActive] = useState(AppState.currentState !== "background");
  useEffect(() => {
    const said = AppState.addEventListener("change", (s) => setActive(s === "active"));
    return () => said.remove();
  }, []);
  return focused && active;
}

/** The cards, the topic asked about last first, kept up to date while the screen is in front. */
export function useCards(inFront: boolean): RequestCard[] {
  const api = useApi();
  const { instance, session } = useApp();
  const qc = useQueryClient();
  const id = instance?.id;
  const cards = useQuery({
    queryKey: ["board", id],
    queryFn: () => unwrap(api.GET("/api/v1/runs/board")),
    retry: false,
  });
  // An instance not updated yet has no cards: nothing to follow.
  const known = cards.isSuccess;
  useEffect(() => {
    if (!inFront || !known || !session) return;
    const ctl = new AbortController();
    void follow(
      `${session.instance.url}/api/v1/runs/board/stream`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        if (e.event !== "board") return;
        try {
          qc.setQueryData(["board", id], JSON.parse(e.data) as RequestCard[]);
        } catch {
          // Not what was expected: the cards stay as they are until the next event.
        }
      },
      { f: streamingFetch as unknown as StreamingFetch, signal: ctl.signal, stop: () => false },
    );
    return () => ctl.abort();
  }, [inFront, known, session, qc, id]);
  return cards.data ?? [];
}

/** Takes a card away at once; it comes back if the instance refuses. */
export function usePutAway() {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["board", instance?.id];
  return useMutation({
    mutationFn: (card: string) =>
      unwrap(api.DELETE("/api/v1/runs/board/{card}", { params: { path: { card } } })),
    onMutate: async (card) => {
      await qc.cancelQueries({ queryKey: key });
      const before = qc.getQueryData<RequestCard[]>(key);
      qc.setQueryData<RequestCard[]>(key, (cards) => cards?.filter((c) => c.id !== card));
      return { before };
    },
    onError: (_, __, context) => qc.setQueryData(key, context?.before),
  });
}
