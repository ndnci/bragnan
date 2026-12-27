"use client";

// The thread of a topic: its exchanges one after the other, as far back as the person went.

import type { Schemas } from "@bragnan/sdk";
import { unwrap } from "@bragnan/sdk";
import { useCallback, useMemo, useRef, useState } from "react";
import { api } from "./api";
import { useUi, type ShownRequest } from "./store";

export type ThreadRequest = Schemas["TopicRequest"];
type Topic = Schemas["TopicRequests"];

export interface ThreadList {
  /** Its topic, or its conversation when it is in none. */
  id: string;
  title: string;
  /** Oldest first. */
  requests: ThreadRequest[];
  /** There are older ones. */
  more: boolean;
  /** When the server said so, or when the last one was sent. */
  asOf: number;
}

/** The latest requests the server gave, after the older ones that were read before them. */
export function joined(known: readonly ThreadRequest[], latest: readonly ThreadRequest[]): ThreadRequest[] {
  const first = latest[0];
  if (!first) return [];
  const given = new Set(latest.map((r) => r.run_id));
  // Those the server no longer gives among the latest are gone, or in another topic.
  const older = known.filter((r) => !given.has(r.run_id) && r.created_at < first.created_at);
  return [...older, ...latest];
}

const same = (a: ThreadList, b: ThreadList) =>
  a.id === b.id &&
  a.title === b.title &&
  a.more === b.more &&
  a.requests.length === b.requests.length &&
  a.requests.every(
    (r, i) =>
      r.run_id === b.requests[i]?.run_id &&
      r.status === b.requests[i].status &&
      r.question === b.requests[i].question,
  );

/**
 * The thread around the request on screen. Until the server says what its topic is, one just sent goes on with
 * the thread it was sent from. `was` itself when nothing changed. `readAt`: when `topic` was read. What was kept of
 * the topic from before the thread went on does not take away what came since: it is being read again.
 */
export function threadOf(
  was: ThreadList | null,
  run: ShownRequest,
  topic: Topic | undefined,
  readAt = 0,
): ThreadList {
  const known = was?.requests.some((r) => r.run_id === run.id);
  if (was && known && readAt < was.asOf) return was;
  if (topic?.requests.some((r) => r.run_id === run.id)) {
    const id = topic.context_id ?? run.conversationId;
    const kept = was?.id === id ? was : null;
    // All of it was given: what is missing is gone, or in another version of the conversation.
    const requests = kept && topic.more ? joined(kept.requests, topic.requests) : topic.requests;
    const further = !!kept && requests.length > topic.requests.length;
    const now = { id, title: topic.title, requests, more: further ? kept.more : topic.more, asOf: readAt };
    return was && same(was, now) ? was : now;
  }
  if (was && known) return was;
  const own: ThreadRequest = {
    run_id: run.id,
    conversation_id: run.conversationId,
    question: run.question,
    status: run.fresh ? "queued" : "",
    created_at: new Date().toISOString(),
    versions: [],
  };
  if (was && run.fresh && was.requests.some((r) => r.conversation_id === run.conversationId)) {
    // A message asked again takes the place of the first one, and of what followed it.
    const instead = was.requests.findIndex((r) => r.run_id === run.edits);
    const before = instead < 0 ? was.requests : was.requests.slice(0, instead);
    return { ...was, requests: [...before, own], asOf: Date.now() };
  }
  return { id: run.conversationId, title: "", requests: [own], more: false, asOf: 0 };
}

/** `list` without the requests deleted since it was read; itself when it has none of them. */
export function without<T extends { requests: ThreadRequest[] }>(list: T, deleted: ReadonlySet<string>): T {
  return list.requests.some((r) => deleted.has(r.run_id))
    ? { ...list, requests: list.requests.filter((r) => !deleted.has(r.run_id)) }
    : list;
}

/** The thread around the request on screen, and the way further back. */
export function useThread(run: ShownRequest, topic: Topic | undefined, readAt: number) {
  const [list, setList] = useState<ThreadList>(() => threadOf(null, run, topic, readAt));
  const deleted = useUi((s) => s.deleted);
  const given = useMemo(() => topic && without(topic, deleted), [topic, deleted]);
  const now = threadOf(without(list, deleted), run, given, readAt);
  if (now !== list) setList(now);
  const [reading, setReading] = useState(false);
  const [failed, setFailed] = useState(false);
  const busy = useRef(false);

  const readOlder = useCallback(async () => {
    const first = now.requests[0];
    if (busy.current || !now.more || !first) return;
    busy.current = true;
    setReading(true);
    setFailed(false);
    try {
      const page = await unwrap(
        api.GET("/api/v1/runs/{id}/topic", {
          params: { path: { id: first.run_id }, query: { before: first.run_id } },
        }),
      );
      setList((l) =>
        l.id === now.id && l.requests[0]?.run_id === first.run_id
          ? { ...l, requests: [...page.requests, ...l.requests], more: page.more }
          : l,
      );
    } catch {
      // Said where they would be, with a button: it does not ask again by itself.
      setFailed(true);
    } finally {
      busy.current = false;
      setReading(false);
    }
  }, [now]);
  return { list: now, reading, failed, readOlder };
}
