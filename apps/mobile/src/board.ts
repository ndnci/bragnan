/** The cards of the requests (ADR-0094) and what is asked of the instance about them. */
import { useEffect, useState } from "react";
import { AppState } from "react-native";
import { useIsFocused } from "expo-router";
import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
  type QueryKey,
} from "@tanstack/react-query";
import { unwrap } from "@bragnan/sdk";
import { follow } from "@bragnan/client";
import { changesOf, EVERYTHING, type ChangeKind, type Changes } from "@bragnan/client/changes";
import { CARDS_AT_MOST, CARDS_AT_ONCE, isOver, joined, type RequestCard } from "@bragnan/client/cards";
import { useApi, useApp } from "./state";

/** Whether the app is in front of the person. */
function useActive(): boolean {
  const [active, setActive] = useState(AppState.currentState !== "background");
  useEffect(() => {
    const said = AppState.addEventListener("change", (s) => setActive(s === "active"));
    return () => said.remove();
  }, []);
  return active;
}

/** Whether the person has this screen in front of them. */
export function useInFront(): boolean {
  const focused = useIsFocused();
  const active = useActive();
  return focused && active;
}

/** What waits in the inbox: actions to answer, and what was not read. */
export function useInboxCount() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["inbox", "count", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/notifications/count")),
  });
}

/**
 * What is on this screen needs no notification any more, unless it waits for a decision; `kind` and `id`
 * as a notification names it. An instance not updated yet does not know this, and nothing is lost.
 */
export function useSeen(kind: string, id: string | null | undefined) {
  const api = useApi();
  const qc = useQueryClient();
  const inFront = useInFront();
  const unread = useInboxCount().data?.unread ?? 0;
  useEffect(() => {
    if (!inFront || !id || unread === 0) return;
    unwrap(api.POST("/api/v1/notifications/seen", { body: { kind, id } }))
      .then((r) => {
        if (r.updated > 0) void qc.invalidateQueries({ queryKey: ["inbox"] });
      })
      .catch(() => undefined);
  }, [inFront, kind, id, unread, api, qc]);
}

/** The cards, the topic asked about last first; `useLive` keeps them up to date. */
export function useCards(): RequestCard[] {
  const api = useApi();
  const { instance } = useApp();
  const cards = useQuery({
    queryKey: ["board", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/runs/board")),
    retry: false,
  });
  return cards.data ?? [];
}

/** What is read again when something of a kind changed (ADR-0189). */
const READ: Record<ChangeKind, QueryKey[]> = {
  inbox: [["inbox"]],
  // A reminder is an automation that runs once.
  automations: [["automations"], ["inbox", "reminders"]],
  computers: [["settings"]],
  people: [["me"], ["people"]],
  // What is counted in a table can be data of the pages.
  tables: [["tables"], ["values"]],
  copies: [["copies"]],
  // The screen of the notes of a file, with its comments; not the text being written ("file-text").
  comments: [["file"]],
  guidance: [["guidance"]],
  pages: [["pages"]],
  threads: [["threads"]],
  values: [["values"]],
  homes: [["homes"]],
  tasks: [["tasks"], ["inbox"]],
  files: [["files"], ["file"]],
  calendar: [["calendar"]],
  memory: [["memory"]],
  health: [["health"]],
  goals: [["goals"]],
  bank: [["bank"]],
  spending: [["billing"]],
};

/**
 * Keeps what is on screen up to date while the app is in front, by one stream: the cards themselves, and the name
 * of what else changed, which is read again then.
 */
export function useLive() {
  const { instance, session, streaming } = useApp();
  const qc = useQueryClient();
  const active = useActive();
  const id = instance?.id;
  useEffect(() => {
    if (!active || !session) return;
    const ctl = new AbortController();
    const again = (changes: Changes) => {
      for (const kind of Object.keys(changes) as ChangeKind[])
        for (const queryKey of READ[kind]) void qc.invalidateQueries({ queryKey });
    };
    void follow(
      `${session.instance.url}/api/v1/runs/board/stream`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        if (e.event === "changed") return again(changesOf(e.data));
        if (e.event !== "board") return;
        try {
          qc.setQueryData(["board", id], JSON.parse(e.data) as RequestCard[]);
        } catch {
          // Not what was expected: the cards stay as they are until the next event.
        }
      },
      // What changed before it was connected was not heard.
      { f: streaming, signal: ctl.signal, stop: () => false, opened: () => again(EVERYTHING) },
    );
    return () => ctl.abort();
  }, [active, session, streaming, qc, id]);
}

/** The cards and those further down the list, asked for as the person goes there (ADR-0119). */
export function useCardsDown(first: RequestCard[]) {
  const api = useApi();
  const { instance } = useApp();
  const [pages, setPages] = useState(0);
  const before = first.filter(isOver).at(-1)?.asked_at;
  const limit = pages * CARDS_AT_ONCE;
  const older = useQuery({
    queryKey: ["board-older", instance?.id, before, limit],
    queryFn: () => unwrap(api.GET("/api/v1/runs/board", { params: { query: { before, limit } } })),
    enabled: limit > 0 && !!before,
    placeholderData: keepPreviousData,
  });
  const rest = limit > 0 ? (older.data ?? []) : [];
  return {
    cards: joined(first, rest),
    more:
      limit === 0 ? !!before && first.length >= CARDS_AT_ONCE : rest.length >= limit && limit < CARDS_AT_MOST,
    busy: older.isFetching,
    next: () => setPages((n) => n + 1),
  };
}

/** The requests that hold every word, in the question, the answer or the topic; the last asked first. */
export function useFoundRequests(words: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["found", instance?.id, words],
    queryFn: () => unwrap(api.GET("/api/v1/runs/search", { params: { query: { q: words, limit: 50 } } })),
    enabled: !!words,
  });
}

/** What the person asked last, or those of their requests that hold these words. */
export function useRecentRequests(words: string, wanted: boolean) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["recent", instance?.id, words],
    queryFn: () =>
      unwrap(api.GET("/api/v1/runs/recent", { params: { query: { q: words || undefined, limit: 20 } } })),
    enabled: wanted,
    staleTime: 0,
    placeholderData: keepPreviousData,
  });
}

/** What opening a request needs to know: a card has it, and so has a request that was found. */
export type Opened = Pick<RequestCard, "run_id" | "conversation_id" | "context_id"> &
  Partial<Pick<RequestCard, "private">> & { title: string };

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
    onSettled: () => qc.invalidateQueries({ queryKey: ["board-older"] }),
  });
}
