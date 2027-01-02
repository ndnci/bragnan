/** What the sites somebody chose published, the last first (ADR-0305), as on the web: the server reads them. */
import { useState } from "react";
import { Linking, Pressable, StyleSheet, View } from "react-native";
import { useQueries } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { feedAddress, MOST_FEEDS, storiesOf, type Story } from "@bragnan/client/news";
import { configOf } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { ApiError, unwrap } from "@bragnan/sdk";
import type { Page, PageTile } from "@/pages";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Button, Field, IconButton, Label, Note, Notice } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { useAnswer, useOff } from "./Embeds";
import type { Part } from "./fields";
import { LINES } from "./parts";
import { TileSkeleton } from "./Waiting";

const READ_MS = 30 * 60_000;

/** Each site by itself: one that does not answer hides none of the others. */
function useNews(urls: readonly string[]) {
  const api = useApi();
  const { instance } = useApp();
  return useQueries({
    queries: urls.map((url) => ({
      queryKey: ["news", instance?.id, url],
      staleTime: READ_MS,
      retry: false,
      queryFn: () => unwrap(api.GET("/api/v1/news", { params: { query: { url } } })),
    })),
  });
}

/** Why a site gives nothing. */
function useWhy() {
  const t = useTranslations("shared.pages");
  const failure = useFailure();
  return (e: unknown) => {
    if (e instanceof ApiError && e.fields.some((f) => f.code === "no_feed")) return t("refused.no_feed");
    return e instanceof ApiError && e.status === 503 ? t("news.silent") : failure(e);
  };
}

/** Those that Bragnan put there wait for a person to look at them. */
export function NewsTile({ page, tile, tone }: { page: Page; tile: PageTile; tone: string }) {
  const t = useTranslations("shared.pages.news");
  const theme = useTheme();
  const answer = useAnswer(page, tile);
  const off = useOff("news");
  const { feeds = [], outside } = configOf(tile.config);
  if (off) return <Note>{t("off")}</Note>;
  if (outside) return <Stories feeds={feeds} />;
  return (
    <View style={own.rest}>
      <View style={[own.mark, { backgroundColor: mix(tone, theme.surface, 0.14) }]}>
        <Icon name="rss" color={tone} size={28} />
      </View>
      {feeds.map((url) => (
        <Text key={url} style={[own.title, { color: theme.text }]}>
          {url}
        </Text>
      ))}
      <Note>{t(page.access === "see" ? "waitsOther" : "waits", { count: feeds.length })}</Note>
      {page.access !== "see" && (
        <Button
          small
          label={t("read", { count: feeds.length })}
          busy={answer.save.isPending}
          onPress={() => answer.give(true)}
        />
      )}
    </View>
  );
}

function Stories({ feeds }: { feeds: string[] }) {
  const t = useTranslations("shared.pages");
  const why = useWhy();
  const [whole, setWhole] = useState(false);
  const read = useNews(feeds);
  const sites = read.flatMap((r) => r.data ?? []);
  // The first that answers is shown: one slow site holds nobody up.
  if (sites.length === 0 && read.some((r) => r.isPending)) return <TileSkeleton kind="news" />;
  const stories = storiesOf(sites);
  return (
    <View style={own.rows}>
      {(whole ? stories : stories.slice(0, LINES)).map((s) => (
        <One key={s.key} story={s} />
      ))}
      {stories.length === 0 && sites.length > 0 && <Note>{t("news.none")}</Note>}
      {!whole && stories.length > LINES && (
        <Button kind="plain" label={t("showMore")} onPress={() => setWhole(true)} />
      )}
      {read.map((r, i) =>
        r.isError && !r.data ? (
          <Notice key={feeds[i]}>{`${siteOf(feeds[i]!)}: ${why(r.error)}`}</Notice>
        ) : null,
      )}
    </View>
  );
}

function One({ story }: { story: Story }) {
  const theme = useTheme();
  const format = useFormatter();
  const { url, title, about, at, site } = story;
  const from = [site, at && format.relativeTime(new Date(at), Date.now())].filter(Boolean).join(" · ");
  return (
    <Pressable
      accessibilityRole={url ? "link" : "text"}
      accessibilityLabel={[title, from].join(", ")}
      disabled={!url}
      onPress={() => url && void Linking.openURL(url).catch(() => undefined)}
      style={({ pressed }) => [own.story, pressed && { opacity: 0.6 }]}
    >
      <Text numberOfLines={3} style={[own.title, { color: theme.text }]}>
        {title}
      </Text>
      {about && (
        <Text numberOfLines={2} style={[own.about, { color: theme.muted }]}>
          {about}
        </Text>
      )}
      <Text numberOfLines={1} style={[own.about, { color: theme.muted }]}>
        {from}
      </Text>
    </Pressable>
  );
}

/** The sites whose news are gathered. Each is tried once its address is written, so that a wrong one is seen here. */
export function NewsFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.news");
  const tt = useTranslations("shared.pages.tile");
  const why = useWhy();
  const feeds = config.feeds?.length ? config.feeds : [""];
  /** The addresses that were tried, as they are asked. */
  const [tried, setTried] = useState<string[]>(config.outside ? feeds : []);
  const answers = useNews(tried);
  const set = (now: string[]) => onChange({ ...config, feeds: now });
  return (
    <View style={own.field}>
      <Label>{t("feeds")}</Label>
      <Note>{t("feedsAbout")}</Note>
      {feeds.map((typed, i) => {
        const url = feedAddress(typed);
        const found = url ? answers[tried.indexOf(url)] : undefined;
        return (
          <View key={i} style={own.one}>
            <View style={own.typed}>
              <Field
                label={tt("linkUrl", { n: i + 1 })}
                value={typed}
                maxLength={500}
                autoCapitalize="none"
                autoCorrect={false}
                keyboardType="url"
                placeholder="example.com"
                onBlur={() => url && !tried.includes(url) && setTried([...tried, url])}
                onChangeText={(now) => set(feeds.map((f, n) => (n === i ? now : f)))}
              />
              {found?.isFetching && <Note>{t("looking")}</Note>}
              {found?.data && <Note>{t("found", { name: found.data.name })}</Note>}
              {found?.isError && <Notice>{why(found.error)}</Notice>}
            </View>
            <IconButton
              icon="trash"
              label={tt("linkRemove", { n: i + 1 })}
              onPress={() => set(feeds.filter((_, n) => n !== i))}
            />
          </View>
        );
      })}
      {feeds.length < MOST_FEEDS && (
        <Actions>
          <Button small kind="light" icon="plus" label={tt("linkAdd")} onPress={() => set([...feeds, ""])} />
        </Actions>
      )}
    </View>
  );
}

const own = StyleSheet.create({
  rows: { gap: 4 },
  field: { gap: 6 },
  one: { flexDirection: "row", alignItems: "flex-end", gap: 6 },
  typed: { flex: 1, gap: 4 },
  story: { gap: 2, paddingVertical: 6 },
  title: { fontSize: 15, lineHeight: 21, fontWeight: "500" },
  about: { fontSize: 13, lineHeight: 18 },
  rest: { alignItems: "center", gap: 10, paddingVertical: 10 },
  mark: { width: 56, height: 56, borderRadius: 18, alignItems: "center", justifyContent: "center" },
});
