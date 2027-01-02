/** Every page of the person at once, as cards with a picture of each (ADR-0260), as on the web. */
import { useState } from "react";
import { Alert, Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useRouter } from "expo-router";
import { useFormatter, useTranslations } from "use-intl";
import { MOST_PAGES, pagesWith, startsFor, startTiles, type Start } from "@bragnan/client/pages";
import { fold } from "@bragnan/client/table";
import { useFirstPage } from "@/layout";
import { isOwn, mayChange, useDeletePage, useLeavePage, useMe, usePages, type Page } from "@/pages";
import { MenuSheet } from "@/ui/AnswerMenu";
import { useFailure } from "@/ui/failure";
import { Badge, Button, Field, IconButton, Note, Notice } from "@/ui/kit";
import { AskForPage } from "@/ui/pages/AskForPage";
import { behindPath } from "@/ui/pages/Behind";
import { Miniature, PageMark } from "@/ui/pages/looks";
import { PageForm } from "@/ui/pages/PageForm";
import { SharePage } from "@/ui/pages/SharePage";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

/** Cards added to the screen at a time. */
const STEP = 12;
/** From this many, looking for one by its words is quicker than by its picture. */
const SEARCHED_FROM = 7;

export default function Pages() {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  const router = useRouter();
  const failure = useFailure();
  const pages = usePages();
  const me = useMe();
  const remove = useDeletePage();
  const opening = useFirstPage();
  const leave = useLeavePage();
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(STEP);
  const [form, setForm] = useState<{ page?: Page; start?: Start } | null>(null);
  const [menu, setMenu] = useState<Page | null>(null);
  const [shared, setShared] = useState<string | null>(null);
  const open = (page: Page) => router.push({ pathname: "/page/[id]", params: { id: page.id } });

  if (form)
    return (
      <>
        <Stack.Screen options={{ title: form.page ? t("settings.tabs.looks") : t("new") }} />
        <PageForm
          page={form.page}
          start={form.start}
          onClose={() => setForm(null)}
          onSaved={(page) => {
            setForm(null);
            if (!form.page) open(page);
          }}
        />
      </>
    );
  const all = pages.data ?? [];
  const sharing = all.find((p) => p.id === shared);
  if (sharing)
    return (
      <>
        <Stack.Screen
          options={{
            title: t("share.title", { name: sharing.name }),
            headerRight: () => <Button kind="plain" label={t("done")} onPress={() => setShared(null)} />,
          }}
        />
        <SharePage page={sharing} />
      </>
    );
  const found = pagesWith(all, search, fold);
  // Those of others are not counted.
  const full = all.filter(isOwn).length >= MOST_PAGES;
  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      keyboardShouldPersistTaps="handled"
      refreshControl={
        <RefreshControl refreshing={pages.isRefetching} onRefresh={() => void pages.refetch()} />
      }
    >
      <Stack.Screen options={{ title: t("title"), headerRight: undefined }} />
      <Note>{t("intro")}</Note>
      {pages.isError && <Notice tone="danger">{failure(pages.error)}</Notice>}
      {opening.failed && <Notice tone="danger">{failure(opening.failed)}</Notice>}
      {remove.isError && <Notice tone="danger">{failure(remove.error)}</Notice>}
      {leave.isError && <Notice tone="danger">{failure(leave.error)}</Notice>}
      {pages.isPending && <SkeletonRows />}
      {all.length > 0 && <Button icon="plus" label={t("new")} disabled={full} onPress={() => setForm({})} />}
      {full && <Note>{t("full", { max: MOST_PAGES })}</Note>}
      {all.length >= SEARCHED_FROM && (
        <Field
          label={t("search")}
          value={search}
          returnKeyType="search"
          onChangeText={(words) => {
            setSearch(words);
            setLimit(STEP);
          }}
        />
      )}
      {pages.data && all.length === 0 && (
        <>
          <AskForPage />
          <Text accessibilityRole="header" style={[styles.name, { color: theme.text }]}>
            {t("starts.title")}
          </Text>
          <Note>{t("starts.about")}</Note>
          {startsFor(me).map((start) => (
            <Pressable
              key={start}
              accessibilityRole="button"
              accessibilityLabel={`${t(`starts.${start}.name`)}. ${t(`starts.${start}.about`)}`}
              onPress={() => setForm({ start })}
              style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}
            >
              <Miniature tiles={startTiles(start, me)} />
              <View style={styles.words}>
                <Text style={[styles.name, { color: theme.text }]}>{t(`starts.${start}.name`)}</Text>
                <Note>{t(`starts.${start}.about`)}</Note>
              </View>
            </Pressable>
          ))}
        </>
      )}
      {all.length > 0 && found.length === 0 && <Note>{t("noneFound", { words: search.trim() })}</Note>}
      {found.slice(0, limit).map((page) => (
        <PageCard
          key={page.id}
          page={page}
          first={opening.first === page.id}
          onOpen={() => open(page)}
          onMore={() => setMenu(page)}
        />
      ))}
      {found.length > limit && (
        <Button kind="plain" label={t("list.next")} onPress={() => setLimit(limit + STEP)} />
      )}
      <MenuSheet
        open={!!menu}
        title={menu?.name ?? ""}
        groups={[
          {
            answers: [
              ...(menu && mayChange(menu)
                ? [{ value: "edit" as const, icon: "pencil" as const, name: t("settings.tabs.looks") }]
                : []),
              ...(opening.can
                ? [
                    menu && opening.first === menu.id
                      ? { value: "home" as const, icon: "home" as const, name: t("first.undo") }
                      : { value: "first" as const, icon: "home" as const, name: t("first.do") },
                  ]
                : []),
              ...(menu && isOwn(menu)
                ? [
                    { value: "share" as const, icon: "share" as const, name: t("share.menu") },
                    { value: "delete" as const, icon: "trash" as const, name: t("delete") },
                  ]
                : [{ value: "leave" as const, icon: "close" as const, name: t("share.leave") }]),
            ],
          },
        ]}
        onClose={() => setMenu(null)}
        onPick={(what) => {
          const page = menu;
          setMenu(null);
          if (!page) return;
          if (what === "edit") return setForm({ page });
          if (what === "first") return opening.choose(page.id);
          if (what === "home") return opening.choose("");
          if (what === "share") return setShared(page.id);
          if (what === "leave")
            return Alert.alert(
              t("sure.pageLeave.title", { name: page.name }),
              t("sure.pageLeave.what", { owner: page.owner ?? "" }),
              [
                { text: t("cancel"), style: "cancel" },
                {
                  text: t("sure.pageLeave.do"),
                  style: "destructive",
                  onPress: () => leave.mutate(page.id),
                },
              ],
            );
          Alert.alert(t("sure.page.title", { name: page.name }), t("sure.page.what"), [
            { text: t("cancel"), style: "cancel" },
            { text: t("sure.page.do"), style: "destructive", onPress: () => remove.mutate(page.id) },
          ]);
        }}
      />
    </ScrollView>
  );
}

function PageCard({
  page,
  first,
  onOpen,
  onMore,
}: {
  page: Page;
  /** It is what opens when the person comes to Bragnan. */
  first: boolean;
  onOpen: () => void;
  onMore: () => void;
}) {
  const t = useTranslations("shared.pages");
  const format = useFormatter();
  const theme = useTheme();
  const path = behindPath(page);
  const holds = page.owner
    ? t("share.by", { name: page.owner })
    : [
        t("holds", { count: page.tiles.length }),
        page.shared && t("share.shared"),
        page.on_the_web && t("share.web"),
      ]
        .filter(Boolean)
        .join(" · ");
  return (
    <View style={[styles.card, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={[page.name, holds, first && t("first.badge")].filter(Boolean).join(", ")}
        onPress={onOpen}
        style={({ pressed }) => pressed && { opacity: 0.75 }}
      >
        <Miniature
          tiles={page.tiles}
          colour={page.colour}
          behind={path && page.picture ? { path, looks: page.picture } : undefined}
        />
        <View style={styles.under}>
          <PageMark page={page} />
          <View style={styles.said}>
            <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
              {page.name}
            </Text>
            <Note>{`${holds} · ${format.relativeTime(new Date(page.updated_at), Date.now())}`}</Note>
          </View>
        </View>
      </Pressable>
      {first && (
        <View style={styles.badge} pointerEvents="none">
          <Badge tone="accent" icon="home">
            {t("first.badge")}
          </Badge>
        </View>
      )}
      <View style={styles.more}>
        <IconButton icon="more" label={t("more", { name: page.name })} onPress={onMore} />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 14 },
  card: { borderWidth: 1, borderRadius: 18, padding: 8 },
  words: { padding: 8, gap: 2 },
  under: {
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    paddingHorizontal: 6,
    paddingTop: 10,
    paddingBottom: 4,
    paddingEnd: 48,
  },
  said: { flex: 1 },
  name: { fontSize: 16, lineHeight: 22, fontWeight: "600" },
  badge: { position: "absolute", end: 16, top: 16 },
  more: { position: "absolute", end: 8, bottom: 10 },
});
