"use client";

import { Button } from "@mantine/core";
import { useIntersection } from "@mantine/hooks";
import { siteOf } from "@bragnan/client/views";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useLinkPreviews, useRunSources, type RunSource } from "@/lib/api";
import { SiteIcon, useShowsPreviews } from "../../answer/links";
import { InfoBadge } from "../../Explain";
import { Part } from "./Part";

/** Shown at first: two lines of a wide window. Only these have the icon of their site, read from their page. */
const FIRST = 8;

/**
 * Where a request looked: the pages it opened, then what its searches found besides. From what its tools really
 * read, not from what the answer says of it (ADR-0235).
 */
export function RunSources({ runId }: { runId: string }) {
  const t = useTranslations("activity.sources");
  const tc = useTranslations("common");
  const previews = useShowsPreviews();
  const found = useRunSources(runId).data ?? [];
  const { ref, entry } = useIntersection();
  const [seen, setSeen] = useState(false);
  if (entry?.isIntersecting && !seen) setSeen(true);
  const [all, setAll] = useState(false);
  const pages = useLinkPreviews(
    runId,
    found.slice(0, FIRST).map((s) => s.url),
    previews && seen,
  );
  if (found.length === 0) return null;
  const read = found.filter((s) => s.read).length;
  return (
    <Part
      title={t("title")}
      note={[
        read > 0 && t("read", { count: read }),
        read < found.length && t("found", { count: found.length - read }),
      ]
        .filter(Boolean)
        .join(" · ")}
    >
      <ul ref={ref} className="run-sources" data-testid="run-sources">
        {(all ? found : found.slice(0, FIRST)).map((source, i) => (
          <Source key={source.url} source={source} run={runId} icon={pages[i]?.data?.icon} />
        ))}
      </ul>
      {found.length > FIRST && (
        <Button size="compact-sm" variant="subtle" className="self-start" onClick={() => setAll((a) => !a)}>
          {all ? tc("showLess") : t("all", { count: found.length })}
        </Button>
      )}
    </Part>
  );
}

function Source({ source, run, icon }: { source: RunSource; run: string; icon?: string | null }) {
  const t = useTranslations("activity.sources");
  const host = siteOf(source.url);
  return (
    <li>
      <span className="run-source-icon">
        <SiteIcon key={icon} run={run} icon={icon} size={18} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5" dir="auto">
        <a href={source.url} target="_blank" rel="noopener noreferrer nofollow" title={source.url}>
          {source.title || host}
        </a>
        <span className="truncate text-xs text-muted" dir="ltr">
          {host}
        </span>
        {source.about && <span className="run-source-about">{source.about}</span>}
      </span>
      {source.read && (
        // Over the link, which covers the whole card.
        <span className="relative z-1 shrink-0">
          <InfoBadge info={t("openedInfo")} size="xs" variant="light" color="teal">
            {t("opened")}
          </InfoBadge>
        </span>
      )}
    </li>
  );
}
