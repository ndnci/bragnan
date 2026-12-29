"use client";

import { routeOf } from "./routes";
import { keepPreviousData, useInfiniteQuery, useMutation, useQuery } from "@tanstack/react-query";
import type { CardState } from "@bragnan/client/cards";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { api } from "./api";

export type RequestTopic = Schemas["RequestTopic"];
export type FoundRequest = Schemas["FoundRequest"];
export type TopicSort = Schemas["TopicSort"];

export interface TopicsQuery {
  q: string;
  states: CardState[];
  sort: TopicSort;
  ascending: boolean;
}

/** Topics asked for at once. */
const TOPICS = 50;
/** Requests found that are shown at once. */
const FOUND = 20;

/** Every topic of the person (ADR-0119), a page after the other. */
export function useRequestTopics({ q, states, sort, ascending }: TopicsQuery, page = TOPICS) {
  return useInfiniteQuery({
    queryKey: ["runs", "topics", q, states.join(), sort, ascending, page],
    placeholderData: keepPreviousData,
    initialPageParam: 0,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/runs/topics", {
          params: {
            query: {
              q: q || undefined,
              states: states.join() || undefined,
              sort,
              ascending,
              offset: pageParam,
              limit: page,
            },
          },
        }),
      ),
    getNextPageParam: (last, pages) => {
      const got = pages.reduce((n, p) => n + p.topics.length, 0);
      return last.topics.length > 0 && got < last.total ? got : undefined;
    },
  });
}

/** Whether the person has no topic yet: known once the list was read, and never asked again after the first one. */
export function useNoTopic(enabled: boolean): boolean {
  const all = useQuery({
    queryKey: ["runs", "topics", "any"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/runs/topics", { params: { query: { limit: 1 } } })),
    select: (page) => page.total === 0,
  });
  return enabled && all.data === true;
}

/** The topics of the pages read, once each: one asked about meanwhile moves from a page to another. */
export function topicsOf(pages: readonly Schemas["RequestTopics"][] | undefined): RequestTopic[] {
  const seen = new Map<string, RequestTopic>();
  for (const page of pages ?? []) for (const t of page.topics) if (!seen.has(t.id)) seen.set(t.id, t);
  return [...seen.values()];
}

/** The requests that hold every word, the last asked first. */
export function useSearchRequests(q: string) {
  return useInfiniteQuery({
    queryKey: ["runs", "search", q],
    enabled: q.length > 0,
    placeholderData: keepPreviousData,
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(api.GET("/api/v1/runs/search", { params: { query: { q, before: pageParam, limit: FOUND } } })),
    getNextPageParam: (last) => (last.length < FOUND ? undefined : last.at(-1)?.created_at),
  });
}

/** Looks for a request with the assistant: a request of its own, to follow like any other. */
export function useFindRequests() {
  return useMutation({
    mutationFn: (question: string) => unwrap(api.POST("/api/v1/runs/find", { body: { question } })),
  });
}

/** Looks for anything there is in Bragnan with the assistant: a screen, a setting, or something of the person's. */
export function useFindAnything() {
  return useMutation({
    mutationFn: (question: string) =>
      unwrap(api.POST("/api/v1/runs/find", { body: { question, everywhere: true } })),
  });
}

export interface Fitting {
  id: string;
  title: string;
  why: string;
}

/**
 * What the assistant found, line by line: `- [title](/requests/ID): why it fits`. Lines still being written
 * wait for their end; `rest` is what it said besides.
 */
export function fittingRequests(text: string): { found: Fitting[]; rest: string } {
  const found: Fitting[] = [];
  const rest: string[] = [];
  for (const line of text.split("\n")) {
    const m = /^\s*(?:[-*]|\d+[.)])?\s*\[(.+?)\]\(\/requests\/([0-9a-f-]{36})\)\s*[:：–-]?\s*(.*)$/i.exec(
      line,
    );
    if (m) {
      if (!found.some((f) => f.id === m[2])) found.push({ title: m[1]!, id: m[2]!, why: m[3]!.trim() });
    } else if (line.trim() && !/^\s*[-*]?\s*\[/.test(line)) rest.push(line.trim());
  }
  return { found, rest: rest.join("\n") };
}

export interface FoundPlace {
  /** An address of the app. */
  to: string;
  title: string;
  why: string;
}

/**
 * What the assistant found in all of Bragnan, line by line: `- [title](address): why it fits`. An address that the app
 * does not have is left out; `rest` is what it said besides.
 */
export function foundPlaces(text: string): { found: FoundPlace[]; rest: string } {
  const found: FoundPlace[] = [];
  const rest: string[] = [];
  for (const line of text.split("\n")) {
    const m = /^\s*(?:[-*]|\d+[.)])?\s*\[(.+?)\]\((\/[^\s)]*)\)\s*[:：–-]?\s*(.*)$/.exec(line);
    if (m) {
      const [, title, to, why] = m as unknown as [string, string, string, string];
      if (routeOf(to) && !found.some((f) => f.to === to)) found.push({ to, title, why: why.trim() });
    } else if (line.trim() && !/^\s*[-*]?\s*\[/.test(line)) rest.push(line.trim());
  }
  return { found, rest: rest.join("\n") };
}

/** Whether two lines say the same: a topic's name is often its question without the punctuation. */
export function sameWords(a: string, b: string): boolean {
  const words = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{M}\p{N}]+/gu, "");
  return words(a) === words(b);
}

export const REQUEST_VIEWS = ["table", "cards", "canvas"] as const;
export type RequestsView = (typeof REQUEST_VIEWS)[number];
const VIEW = "bragnan.requests.view";

/** The view of the topics last chosen in this browser. */
export function keptView(): RequestsView {
  try {
    const kept = localStorage.getItem(VIEW);
    return REQUEST_VIEWS.find((v) => v === kept) ?? "table";
  } catch {
    return "table";
  }
}

export function keepView(view: RequestsView) {
  try {
    localStorage.setItem(VIEW, view);
  } catch {
    // A browser that keeps nothing opens on the table.
  }
}
