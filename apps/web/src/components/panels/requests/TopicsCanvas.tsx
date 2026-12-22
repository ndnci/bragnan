"use client";

import { Tooltip } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import { stateOf, toneOf } from "@bragnan/client/cards";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import { packed, radiusOf } from "@/lib/bubbles";
import type { RequestTopic } from "@/lib/requests";
import { useRelativeTime } from "@/lib/time";

/** The topics as bubbles: the more requests one holds, the bigger; its colour says where it is at. */
export function TopicsCanvas({
  topics,
  onOpen,
}: {
  topics: readonly RequestTopic[];
  onOpen: (topic: RequestTopic) => void;
}) {
  const t = useTranslations("cards");
  const all = useTranslations("allRequests");
  const ago = useRelativeTime();
  const { ref, width } = useElementSize<HTMLUListElement>();
  const sizes = topics.map((x) => x.requests).join();
  const { places, height } = useMemo(
    () =>
      width > 0
        ? packed(
            sizes.split(",").map((n) => radiusOf(Number(n))),
            width,
          )
        : { places: [], height: 0 },
    [sizes, width],
  );
  return (
    <>
      <p className="m-0 text-xs text-muted">{all("bubbles")}</p>
      <ul ref={ref} className="request-bubbles" style={{ height: Math.max(height, 240) }}>
        {topics.map((topic, i) => {
          const at = places[i];
          if (!at) return null;
          const state = t(`state.${stateOf(topic)}`);
          return (
            <li
              key={topic.id}
              data-testid="request-topic"
              style={{
                width: at.r * 2,
                height: at.r * 2,
                transform: `translate(${at.x - at.r}px, ${at.y - at.r}px)`,
              }}
            >
              <Tooltip
                multiline
                maw={280}
                label={
                  <span className="flex flex-col gap-0.5">
                    <strong>{topic.title}</strong>
                    <span className="line-clamp-3">{topic.question}</span>
                    <span>{`${state} · ${ago(topic.asked_at)} · ${t("count", { count: topic.requests })}`}</span>
                  </span>
                }
              >
                <button
                  type="button"
                  className="request-bubble"
                  data-tone={toneOf(topic)}
                  aria-label={t("openLabel", { title: topic.title, state })}
                  onClick={() => onOpen(topic)}
                >
                  <span className="line-clamp-3" dir="auto">
                    {topic.title}
                  </span>
                </button>
              </Tooltip>
            </li>
          );
        })}
      </ul>
    </>
  );
}
