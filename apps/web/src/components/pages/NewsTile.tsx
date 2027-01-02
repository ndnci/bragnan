"use client";

import { ActionIcon, Button, Input, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconRss, IconTrash } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { feedAddress, MOST_FEEDS, storiesOf, type Story } from "@bragnan/client/news";
import { configOf, type TileConfig } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { useMe, useNews } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import type { Page, PageTile } from "@/lib/pages";
import { useRelativeTime } from "@/lib/time";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { useAnswer } from "./EmbedTiles";
import { TileSkeleton } from "./Waiting";

/** Why a site gives nothing, in the words of its address when it has some. */
function useWhy() {
  const t = useTranslations("pages.news");
  const tc = useTranslations();
  return (error: unknown) =>
    fieldErrors(error, tc).url ??
    (error instanceof ApiError && error.status === 503 ? t("silent") : errorMessage(error, tc));
}

/** What the sites somebody chose published, the last first. Those that Bragnan put there wait for a person to look at them. */
export function NewsTile({ page, tile }: { page: Page; tile: PageTile }) {
  const t = useTranslations("pages.news");
  const tips = useTranslations("tips.pages");
  const answer = useAnswer(page, tile);
  const me = useMe().data;
  const { feeds = [], outside } = configOf(tile.config);
  if (me && !me.features?.includes("news")) return <p className="m-0 text-sm text-muted">{t("off")}</p>;
  if (outside) return <Stories feeds={feeds} />;
  return (
    <div className="flex min-h-full flex-col items-center justify-center gap-3 p-2 text-center">
      <span className="grid size-14 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <IconRss size={28} stroke={1.5} aria-hidden="true" />
      </span>
      <ul
        className="m-0 flex max-w-full list-none flex-col gap-0.5 p-0 text-sm font-medium [overflow-wrap:anywhere]"
        dir="ltr"
      >
        {feeds.map((url) => (
          <li key={url}>{url}</li>
        ))}
      </ul>
      <p className="m-0 max-w-[420px] text-xs text-muted">
        {t(page.access === "see" ? "waitsOther" : "waits", { count: feeds.length })}
      </p>
      {page.access !== "see" && (
        <Explained info={tips("newsRead")}>
          <Button size="sm" loading={answer.pending} onClick={() => answer.give(true)}>
            {t("read", { count: feeds.length })}
          </Button>
        </Explained>
      )}
    </div>
  );
}

function Stories({ feeds }: { feeds: string[] }) {
  const t = useTranslations("pages.news");
  const why = useWhy();
  const read = useNews(feeds);
  const sites = read.flatMap((r) => r.data ?? []);
  // The first that answers is shown: one slow site holds nobody up.
  if (sites.length === 0 && read.some((r) => r.isPending)) return <TileSkeleton kind="news" />;
  const stories = storiesOf(sites);
  const silent = read.flatMap((r, i) => (r.isError && !r.data ? [{ url: feeds[i]!, error: r.error }] : []));
  return (
    <div className="flex flex-col gap-3">
      {stories.length > 0 && (
        <ul className="m-0 -mx-2 flex list-none flex-col gap-0.5 p-0">
          {stories.map((s) => (
            <li key={s.key}>
              <One story={s} />
            </li>
          ))}
        </ul>
      )}
      {stories.length === 0 && sites.length > 0 && <p className="m-0 text-sm text-muted">{t("none")}</p>}
      {silent.map(({ url, error }) => (
        <Notice key={url} tone="warn">
          <b dir="ltr">{siteOf(url)}</b>: {why(error)}
        </Notice>
      ))}
    </div>
  );
}

function One({ story }: { story: Story }) {
  const ago = useRelativeTime();
  const said = (
    <>
      <span className="line-clamp-3 text-sm font-medium" dir="auto">
        {story.title}
      </span>
      {story.about && (
        <span className="line-clamp-2 text-xs text-muted" dir="auto">
          {story.about}
        </span>
      )}
      <span className="truncate text-xs text-muted">
        <bdi>{story.site}</bdi>
        {story.at && ` · ${ago(story.at)}`}
      </span>
    </>
  );
  const look = "flex flex-col gap-0.5 rounded-lg px-2 py-1.5 text-start";
  return story.url ? (
    <a
      className={`${look} text-inherit no-underline hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]`}
      href={story.url}
      target="_blank"
      rel="noopener noreferrer nofollow"
    >
      {said}
    </a>
  ) : (
    <div className={look}>{said}</div>
  );
}

/** The sites whose news are gathered. Each is tried once its address is written, so that a wrong one is seen here. */
export function NewsFields({
  config,
  error,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.news");
  const tt = useTranslations("pages.tile");
  const why = useWhy();
  const feeds = config.feeds?.length ? config.feeds : [""];
  /** The addresses that were tried, as they are asked. */
  const [tried, setTried] = useState<string[]>(config.outside ? feeds : []);
  const answers = useNews(tried);
  const set = (now: string[]) => onChange({ ...config, feeds: now });
  const aboutOf = (typed: string) => {
    const url = feedAddress(typed);
    const at = url ? tried.indexOf(url) : -1;
    const found = at < 0 ? undefined : answers[at];
    if (found?.data) return { found: t("found", { name: found.data.name }) };
    if (found?.isError) return { error: why(found.error) };
    return { looking: found?.isFetching };
  };
  return (
    <Input.Wrapper label={t("feeds")} description={t("feedsAbout")} error={error} labelElement="div">
      <ul className="m-0 mt-2 flex list-none flex-col gap-2 p-0">
        {feeds.map((typed, i) => {
          const { found, error: wrong, looking } = aboutOf(typed);
          return (
            <li key={i} className="flex items-start gap-2">
              <TextInput
                className="min-w-0 flex-1"
                inputMode="url"
                data-autofocus={i === 0 || undefined}
                aria-label={tt("linkUrl", { n: i + 1 })}
                placeholder="example.com"
                maxLength={500}
                dir="ltr"
                value={typed}
                description={found ?? (looking ? t("looking") : undefined)}
                inputWrapperOrder={["label", "input", "description", "error"]}
                error={wrong}
                onBlur={() => {
                  const url = feedAddress(typed);
                  if (url && !tried.includes(url)) setTried([...tried, url]);
                }}
                onChange={(e) => set(feeds.map((f, n) => (n === i ? e.currentTarget.value : f)))}
              />
              <Tooltip label={tt("linkRemove", { n: i + 1 })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={36}
                  aria-label={tt("linkRemove", { n: i + 1 })}
                  onClick={() => set(feeds.filter((_, n) => n !== i))}
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          );
        })}
      </ul>
      {feeds.length < MOST_FEEDS && (
        <Button
          className="mt-2"
          size="compact-sm"
          variant="subtle"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => set([...feeds, ""])}
        >
          {tt("linkAdd")}
        </Button>
      )}
    </Input.Wrapper>
  );
}
