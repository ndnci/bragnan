"use client";

import type { ReactNode } from "react";
import { sameWords } from "@/lib/requests";
import { useRelativeTime } from "@/lib/time";
import { StateDot } from "../../requests/RequestCards";

/** A request that was found, with the words that made it so. */
export function FoundRow({
  title,
  topic,
  state,
  at,
  onOpen,
  children,
}: {
  title: string;
  topic?: string | null;
  state?: string;
  at?: string;
  onOpen: () => void;
  children: ReactNode;
}) {
  const ago = useRelativeTime();
  return (
    <li data-testid="found-request">
      <button
        type="button"
        onClick={onOpen}
        className="flex w-full cursor-pointer flex-col gap-1 rounded-xl border border-line bg-bg px-3 py-2 text-start hover:bg-surface"
      >
        <span className="flex w-full items-center gap-2">
          {state && <StateDot card={{ state }} />}
          <span className="min-w-0 flex-1 truncate text-sm text-ink" dir="auto">
            {title}
          </span>
          {at && (
            <time dateTime={at} className="shrink-0 text-xs text-muted">
              {ago(at)}
            </time>
          )}
        </span>
        <span className="line-clamp-2 text-xs text-muted" dir="auto">
          {children}
        </span>
        {topic && !sameWords(topic, title) && (
          <span className="max-w-full truncate text-[11px] text-muted" dir="auto">
            {topic}
          </span>
        )}
      </button>
    </li>
  );
}
