/**
 * Where the links of an answer lead (ADR-0235): those that follow one another are cards, one on a line, with the picture,
 * the title and the icon of their page; the sources of a request are a list. The instance reads the pages: this phone
 * asks nothing of any site before a link is pressed.
 */
import { useState, type ReactNode } from "react";
import { Image, Linking, Pressable, StyleSheet, View } from "react-native";
import { useQueries, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import type { LinkCard } from "@bragnan/client/links";
import { siteOf } from "@bragnan/client/views";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Text } from "@/ui/Text";
import { Icon } from "../icons";
import { Badge } from "../kit";
import { useSource, webPicture } from "../pictures";
import { useTheme } from "../theme";
import { Act } from "./Act";
import { useAnswer } from "./context";

const open = (url: string) => void Linking.openURL(url).catch(() => undefined);
/** Sources shown at first. */
const FIRST = 6;

function useShowsPreviews(): boolean {
  const api = useApi();
  const { instance, demo } = useApp();
  const me = useQuery({
    queryKey: ["me", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/me")),
    enabled: !demo,
  }).data;
  // An instance not updated yet says nothing of it.
  return me?.features?.includes("link_previews") ?? false;
}

/** How the answer writes the words said of a link: `Markdown` gives it, since it draws these cards. */
type Say = (content: LinkCard["said"]) => ReactNode;

/** The cards, once the answer is whole; `instead`: what was written. */
export function LinkCards({ cards, instead, say }: { cards: LinkCard[]; instead: ReactNode; say: Say }) {
  const { id, written } = useAnswer();
  const shown = useShowsPreviews();
  return shown && written && id ? <Cards run={id} cards={cards} say={say} /> : instead;
}

function Cards({ run, cards, say }: { run: string; cards: LinkCard[]; say: Say }) {
  const api = useApi();
  const { instance } = useApp();
  const pages = useQueries({
    queries: cards.map(({ url }) => ({
      queryKey: ["link", instance?.id, run, url],
      queryFn: async (): Promise<Schemas["LinkPreviewDto"] | null> => {
        try {
          return await unwrap(
            api.GET("/api/v1/runs/{id}/link", { params: { path: { id: run }, query: { url } } }),
          );
        } catch (err) {
          if (err instanceof ApiError && err.status === 404) return null;
          throw err;
        }
      },
      staleTime: Infinity,
      retry: false,
    })),
  });
  return (
    <View style={styles.cards}>
      {cards.map((card, i) => (
        <OneCard key={i} run={run} card={card} page={pages[i]?.data ?? null} say={say} />
      ))}
    </View>
  );
}

function OneCard({
  run,
  card,
  page,
  say,
}: {
  run: string;
  card: LinkCard;
  page: Schemas["LinkPreviewDto"] | null;
  say: Say;
}) {
  const theme = useTheme();
  const { source } = useSource(page?.picture ? webPicture(run, page.picture) : undefined);
  const site = siteOf(card.url);
  const title = card.title ?? page?.title ?? site;
  return (
    <Pressable
      accessibilityRole="link"
      accessibilityLabel={`${title}, ${site}`}
      onPress={() => open(card.url)}
      style={({ pressed }) => [
        styles.card,
        { borderColor: theme.line, backgroundColor: theme.surface, opacity: pressed ? 0.75 : 1 },
      ]}
    >
      {source && <Image source={source} style={styles.picture} resizeMode="cover" accessible={false} />}
      <View style={styles.words}>
        <Site run={run} site={site} icon={page?.icon} />
        <Text numberOfLines={2} style={[styles.title, { color: theme.text }]}>
          {title}
        </Text>
        {card.said.length > 0 ? (
          <Text style={[styles.about, { color: theme.muted }]}>{say(card.said)}</Text>
        ) : (
          page?.about && (
            <Text numberOfLines={3} style={[styles.about, { color: theme.muted }]}>
              {page.about}
            </Text>
          )
        )}
      </View>
    </Pressable>
  );
}

function Site({ run, site, icon }: { run: string; site: string; icon?: string | null }) {
  const theme = useTheme();
  const { source } = useSource(icon ? webPicture(run, icon) : undefined);
  return (
    <View style={styles.site}>
      {source ? (
        <View style={styles.plate}>
          <Image source={source} style={styles.icon} accessible={false} />
        </View>
      ) : (
        <Icon name="web" size={15} color={theme.muted} />
      )}
      <Text numberOfLines={1} style={[styles.host, { color: theme.muted }]}>
        {site}
      </Text>
    </View>
  );
}

/** Where a request looked: the pages it opened, then what its searches found besides. */
export function Sources({ runId }: { runId: string }) {
  const t = useTranslations("shared.sources");
  const theme = useTheme();
  const { api, instance, demo } = useApp();
  const [all, setAll] = useState(false);
  const found =
    useQuery({
      queryKey: ["sources", instance?.id, runId],
      enabled: !!api && !demo,
      retry: false,
      queryFn: () => unwrap(api!.GET("/api/v1/runs/{id}/sources", { params: { path: { id: runId } } })),
    }).data ?? [];
  if (found.length === 0) return null;
  return (
    <View style={[styles.sources, { borderColor: theme.line }]}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
        {t("title")}
      </Text>
      {(all ? found : found.slice(0, FIRST)).map((s) => (
        <Pressable
          key={s.url}
          accessibilityRole="link"
          onPress={() => open(s.url)}
          style={({ pressed }) => [styles.source, { opacity: pressed ? 0.7 : 1 }]}
        >
          <View style={styles.sourceWords}>
            <Text numberOfLines={2} style={[styles.sourceTitle, { color: theme.text }]}>
              {s.title || siteOf(s.url)}
            </Text>
            <Text numberOfLines={1} style={[styles.host, { color: theme.muted }]}>
              {siteOf(s.url)}
            </Text>
          </View>
          {s.read && <Badge tone="ok">{t("opened")}</Badge>}
        </Pressable>
      ))}
      {!all && found.length > FIRST && (
        <Act label={t("all", { count: found.length })} onPress={() => setAll(true)} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  cards: { gap: 10 },
  card: { overflow: "hidden", borderWidth: StyleSheet.hairlineWidth, borderRadius: 14 },
  picture: { width: "100%", aspectRatio: 1.91 },
  words: { gap: 4, padding: 12 },
  site: { flexDirection: "row", alignItems: "center", gap: 6 },
  // Most sites draw their icon in black, for a pale page.
  plate: { padding: 2, borderRadius: 5, backgroundColor: "#fff" },
  icon: { width: 16, height: 16, borderRadius: 3 },
  host: { flexShrink: 1, fontSize: 12.5, lineHeight: 17 },
  title: { fontSize: 15.5, lineHeight: 21, fontWeight: "600" },
  about: { fontSize: 13.5, lineHeight: 19 },
  sources: { gap: 10, borderTopWidth: StyleSheet.hairlineWidth, paddingTop: 12 },
  source: { flexDirection: "row", alignItems: "center", gap: 10 },
  sourceWords: { flex: 1, gap: 1 },
  sourceTitle: { fontSize: 14, lineHeight: 19, fontWeight: "500" },
});
