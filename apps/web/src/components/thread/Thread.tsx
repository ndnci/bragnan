"use client";

import type { Ask } from "../answer/context";
import { ActionIcon, Button, Loader, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronsDown } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Schemas } from "@bragnan/sdk";
import type { ShownRequest } from "@/lib/store";
import { useThread, type ThreadRequest } from "@/lib/thread";
import { keepPlace, placeOf, stillOne, type Place } from "@/lib/threadPlace";
import { Asked } from "./Asked";
import { PastExchange, Waiting } from "./PastExchange";
import "./thread.css";

/** Exchanges this far from the screen are read already; the others only keep their question and their room. */
const AHEAD = 1000;
/** Closer than this to the end, it is reached. */
const NEAR = 24;
/** Closer than this to the start, the older ones are asked for. */
const SOON = 800;
/** What stays free above the request a thread opens at. */
const ABOVE = 8;

const OVER = new Set(["succeeded", "failed", "cancelled"]);

const NONE_NEAR: {
  near: ReadonlySet<string>;
  /** How high those that left were. */
  heights: ReadonlyMap<string, number>;
} = { near: new Set(), heights: new Map() };

const atEnd = (box: HTMLElement) => box.scrollHeight - box.clientHeight - box.scrollTop <= NEAR;

/**
 * The topic of the request on screen as a thread: every exchange, one under the other, the request on screen
 * (`children`) at its place among them. Only those near the screen are read. What is on screen does not move
 * while the others are read, nor when the page is loaded again.
 */
export function Thread({
  run,
  topic,
  topicReadAt,
  onOpen,
  onAsk,
  asking,
  brief = false,
  children,
}: {
  run: ShownRequest;
  topic: Schemas["TopicRequests"] | undefined;
  /** When the server gave it. */
  topicReadAt: number;
  onOpen: (request: ThreadRequest, how: "show" | "answer" | "details") => void;
  /** Sends the next message. */
  onAsk: Ask;
  asking: boolean;
  /** The other answers are cut short: the whole of the one on screen is beside. */
  brief?: boolean;
  children: ReactNode;
}) {
  const t = useTranslations("thread");
  const toEnd = useTranslations("answer")("toEnd");
  const { list, reading, failed, readOlder } = useThread(run, topic, topicReadAt);
  const box = useRef<HTMLElement>(null);
  const items = useRef<HTMLOListElement>(null);
  const [{ near, heights }, setNear] = useState(NONE_NEAR);
  const [ended, setEnded] = useState(true);

  /** Stays at the end as it grows: for a request just sent, or when the person went there. */
  const pinned = useRef(!!run.fresh);
  /** Where it has to be, until the person moves it; it may not be high enough yet. */
  const goal = useRef<Place | null>(null);
  /** What does not move. */
  const still = useRef<Place | null>(null);
  const lastTop = useRef(0);
  const shown = useRef("");

  const older = useRef(readOlder);
  useEffect(() => {
    older.current = readOlder;
  }, [readOlder]);
  const canAsk = useRef(true);
  useEffect(() => {
    canAsk.current = !failed;
  }, [failed]);

  /** Notes where it is, after it moved. */
  const note = useCallback(() => {
    const el = box.current;
    const all = items.current;
    if (!el || !all) return;
    const from = el.getBoundingClientRect().top;
    still.current = stillOne(
      [...all.children].map((li) => {
        const { top, bottom } = li.getBoundingClientRect();
        return { run: (li as HTMLElement).dataset.run ?? "", top: top - from, bottom: bottom - from };
      }),
      el.clientHeight,
    );
    lastTop.current = el.scrollTop;
    const end = atEnd(el);
    setEnded(end);
    if (!goal.current && still.current) keepPlace(shown.current, still.current);
    if (el.scrollTop < SOON && canAsk.current) void older.current();
  }, []);

  /** Puts it back where it was, after what it holds changed. */
  const hold = useCallback(() => {
    const el = box.current;
    const all = items.current;
    if (!el || !all) return;
    // Something else moved it since: an answer being written, which keeps its last words in view.
    if (el.scrollTop > lastTop.current + 1) goal.current = null;
    // While it is written, an answer follows its own end (lib/followEnd.ts): here, only what is read above it moves it.
    else if (
      goal.current ||
      !pinned.current ||
      all.querySelector("[data-current] .run-answer[aria-busy=true]")
    ) {
      const to = goal.current ?? still.current;
      const li = to && [...all.children].find((c) => (c as HTMLElement).dataset.run === to.run);
      if (li) el.scrollTop += li.getBoundingClientRect().top - el.getBoundingClientRect().top - to.offset;
    } else {
      el.scrollTop = el.scrollHeight;
    }
    note();
  }, [note]);

  // Another request on screen: the one just sent is at the end, one opened from elsewhere is brought there.
  useLayoutEffect(() => {
    const first = shown.current === "";
    shown.current = run.id;
    const el = box.current;
    const li = items.current?.querySelector<HTMLElement>("[data-current]");
    if (!el || !li) return;
    if (run.fresh) {
      pinned.current = true;
      goal.current = null;
    } else {
      const { top, bottom } = li.getBoundingClientRect();
      const edge = el.getBoundingClientRect();
      const seen = !first && top < edge.bottom && bottom > edge.top;
      pinned.current = false;
      if (!seen) goal.current = (first && placeOf(run.id)) || { run: run.id, offset: ABOVE };
    }
    hold();
  }, [run.id, run.fresh, hold]);

  // The place kept from before may be on an exchange that is gone.
  useEffect(() => {
    const to = goal.current;
    if (topic && to && !list.requests.some((r) => r.run_id === to.run)) {
      goal.current = { run: run.id, offset: ABOVE };
      hold();
    }
  }, [topic, list, run.id, hold]);

  useEffect(() => {
    const el = box.current;
    const all = items.current;
    if (!el || !all) return;
    const onScroll = () => {
      // Not where it was put last: the person moved it, by whatever means.
      if (Math.abs(el.scrollTop - lastTop.current) > 1) goal.current = null;
      if (!goal.current) pinned.current = atEnd(el);
      note();
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    const sizes = new ResizeObserver(hold);
    sizes.observe(all);
    sizes.observe(el);
    if (all.previousElementSibling) sizes.observe(all.previousElementSibling);
    return () => {
      el.removeEventListener("scroll", onScroll);
      sizes.disconnect();
    };
  }, [hold, note]);

  // Which ones are near the screen.
  const count = list.requests.length;
  const which = `${list.id} ${list.requests[0]?.run_id} ${count}`;
  useEffect(() => {
    const all = items.current;
    if (!all) return;
    const seen = new IntersectionObserver(
      (entries) =>
        setNear((was) => {
          const now = new Set(was.near);
          const high = new Map(was.heights);
          for (const { target, isIntersecting, boundingClientRect } of entries) {
            const id = (target as HTMLElement).dataset.run;
            if (!id) continue;
            if (isIntersecting) now.add(id);
            // Nothing the person is in is taken away.
            else if (now.has(id) && !target.contains(document.activeElement)) {
              high.set(id, boundingClientRect.height);
              now.delete(id);
            }
          }
          return { near: now, heights: high };
        }),
      { root: box.current, rootMargin: `${AHEAD}px 0px` },
    );
    for (const li of all.children) seen.observe(li);
    return () => seen.disconnect();
  }, [which]);

  const goToEnd = () => {
    const el = box.current;
    if (!el) return;
    goal.current = null;
    pinned.current = true;
    // At once: on the way there, exchanges would be read for nothing.
    el.scrollTop = el.scrollHeight;
  };

  return (
    <div className="thread-frame">
      <section
        ref={box}
        className="thread"
        data-brief={brief || undefined}
        aria-label={list.title ? t("label", { title: list.title }) : t("untitled")}
        // Scrolls with the keyboard too.
        tabIndex={0}
        data-testid="thread"
      >
        <div className="thread-start" data-more={list.more || undefined}>
          {reading && <Loader size="sm" color="accent" aria-label={t("reading")} />}
          {failed && (
            <Alert color="red" title={t("notRead")}>
              <Button size="xs" variant="light" onClick={() => void readOlder()}>
                {t("again")}
              </Button>
            </Alert>
          )}
          {!list.more && list.title && count > 1 && (
            <p className="over-sky m-0 text-center text-xs text-muted" dir="auto">
              {list.title}
            </p>
          )}
        </div>
        <ol ref={items} className="thread-list">
          {list.requests.map((r) => (
            <li key={r.run_id} data-run={r.run_id} data-current={r.run_id === run.id || undefined}>
              {r.run_id === run.id ? (
                children
              ) : near.has(r.run_id) ? (
                <PastExchange
                  request={r}
                  height={heights.get(r.run_id)}
                  onOpen={onOpen}
                  onAsk={onAsk}
                  asking={asking}
                  brief={brief}
                />
              ) : (
                <div className="thread-exchange" style={{ minHeight: heights.get(r.run_id) ?? 160 }}>
                  <Asked runId={r.run_id} question={r.question} busy={!OVER.has(r.status)} marks={false} />
                  <Waiting />
                </div>
              )}
            </li>
          ))}
        </ol>
      </section>
      {!ended && (
        <Tooltip label={toEnd}>
          <ActionIcon
            variant="default"
            size={34}
            radius="xl"
            className="thread-end"
            aria-label={toEnd}
            onClick={goToEnd}
          >
            <IconChevronsDown size={18} stroke={1.8} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
    </div>
  );
}
