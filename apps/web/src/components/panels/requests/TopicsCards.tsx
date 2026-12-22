"use client";

import { stateOf, toneOf } from "@bragnan/client/cards";
import { useTranslations } from "next-intl";
import type { RequestTopic } from "@/lib/requests";
import { useRelativeTime } from "@/lib/time";
import { StateDot } from "../../requests/RequestCards";

/** The topics as cards, with what was asked last. */
export function TopicsCards({
  topics,
  onOpen,
}: {
  topics: readonly RequestTopic[];
  onOpen: (topic: RequestTopic) => void;
}) {
  const t = useTranslations("cards");
  const ago = useRelativeTime();
  return (
    <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3 p-0">
      {topics.map((topic) => (
        <li
          key={topic.id}
          className="request-card flex flex-col gap-2"
          data-testid="request-topic"
          data-tone={toneOf(topic)}
        >
          <span className="flex items-center gap-2">
            <StateDot card={topic} />
            <button
              type="button"
              className="request-open min-w-0 flex-1 cursor-pointer truncate border-0 bg-transparent p-0 text-start text-[13px] font-medium text-ink"
              dir="auto"
              aria-label={t("openLabel", { title: topic.title, state: t(`state.${stateOf(topic)}`) })}
              onClick={() => onOpen(topic)}
            >
              {topic.title}
            </button>
          </span>
          <span className="line-clamp-3 min-h-[3lh] text-xs text-muted" dir="auto">
            {topic.question}
          </span>
          <span className="text-[11px] text-muted">
            <time dateTime={topic.asked_at}>{ago(topic.asked_at)}</time>
            {` · ${t("count", { count: topic.requests })}`}
          </span>
        </li>
      ))}
    </ul>
  );
}
