/** The shared spaces (ADR-0271): what their members say to Bragnan together, as on the web. */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { SafeAreaView } from "react-native-safe-area-context";
import { useFormatter, useTranslations } from "use-intl";
import { useShared, useThreads, type Space, type SpaceThread } from "@/spaces";
import { useMyInvitations } from "@/people";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { AboveKeyboard, Note, Notice, Screen } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { FromMenu, ListMenu, useWayBack } from "@/ui/ListMenu";
import { Members } from "@/ui/spaces/Members";
import { MyInvitations } from "@/ui/spaces/MyInvitations";
import { SpaceAutomations } from "@/ui/spaces/SpaceAutomations";
import { SpaceSettings } from "@/ui/spaces/SpaceSettings";
import { WriteInSpace } from "@/ui/spaces/WriteInSpace";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

/** What is in a space. */
type Page = "conversations" | "automations" | "members" | "settings";

export default function Spaces() {
  const { space: chosen } = useLocalSearchParams<{ space?: string }>();
  const t = useTranslations("shared.spaces");
  const theme = useTheme();
  const shared = useShared();
  const invited = useMyInvitations();
  const spaces = shared?.spaces;
  // The only one is opened at once, unless an invitation waits for an answer above it.
  const alone = spaces?.length === 1 && invited.isFetched && !invited.data?.length;
  const space = spaces?.find((w) => w.id === chosen) ?? (alone ? spaces[0] : undefined);
  if (space) return <OneSpace space={space} talks={!!shared?.talks} />;
  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      <MyInvitations />
      <Note>{t("intro")}</Note>
      {!spaces && <SkeletonRows />}
      {spaces?.length === 0 && (
        <View style={styles.none}>
          <Icon name="people" color={theme.accent} size={36} />
          <Text style={[styles.title, { color: theme.text }]}>{t("none.title")}</Text>
          <Note>{t("none.about")}</Note>
        </View>
      )}
      {spaces?.map((w) => (
        <SpaceCard key={w.id} space={w} />
      ))}
    </Screen>
  );
}

function SpaceCard({ space }: { space: Space }) {
  const t = useTranslations("shared.spaces");
  const theme = useTheme();
  const router = useRouter();
  const threads = useThreads(space.id).data ?? [];
  const unread = threads.filter((x) => x.unread).length;
  const holds = unread > 0 ? t("unread", { count: unread }) : t("conversations", { count: threads.length });
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${space.name}, ${holds}`}
      onPress={() => router.push({ pathname: "/spaces", params: { space: space.id } })}
      style={({ pressed }) => [
        styles.card,
        { borderColor: theme.line, backgroundColor: theme.surface, opacity: pressed ? 0.75 : 1 },
      ]}
    >
      <Icon name="people" color={theme.accent} />
      <View style={styles.words}>
        <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
          {space.name}
        </Text>
        <Note>{holds}</Note>
      </View>
      {unread > 0 && <View style={[styles.dot, { backgroundColor: theme.accent }]} />}
    </Pressable>
  );
}

function OneSpace({ space, talks }: { space: Space; talks: boolean }) {
  const t = useTranslations("shared.spaces");
  const tp = useTranslations("shared.people");
  const theme = useTheme();
  const router = useRouter();
  const failure = useFailure();
  const threads = useThreads(talks ? space.id : undefined);
  const [view, setView] = useState<Page | null>(null);
  useWayBack(view && (() => setView(null)));
  const list = useRef<ComponentRef<typeof ScrollView>>(null);
  const first = threads.data?.[0]?.id;
  // The last one written in goes up to the top.
  useEffect(() => list.current?.scrollTo({ y: 0 }), [first]);
  const open = (id: string) => router.push({ pathname: "/thread/[id]", params: { id } });
  const nameOf = (v: Page) =>
    v === "members" ? tp("membersShort") : v === "settings" ? tp("settings") : t(`views.${v}`);
  if (!view)
    return (
      <Screen>
        <Stack.Screen options={{ title: space.name }} />
        <ListMenu
          label={space.name}
          pages={[
            ...(talks
              ? ([
                  { id: "conversations", label: nameOf("conversations"), icon: "chat" },
                  { id: "automations", label: nameOf("automations"), icon: "bolt" },
                ] as const)
              : []),
            { id: "members", label: nameOf("members"), icon: "people" },
            { id: "settings", label: nameOf("settings"), icon: "settings" },
          ]}
          onOpen={setView}
        />
      </Screen>
    );
  return (
    <SafeAreaView edges={["bottom"]} style={[styles.whole, { backgroundColor: theme.bg }]}>
      <Stack.Screen options={{ title: space.name }} />
      <FromMenu label={space.name} name={nameOf(view)} onBack={() => setView(null)} />
      {view === "automations" && <SpaceAutomations space={space} onOpen={open} />}
      {view === "members" && <Members space={space} />}
      {view === "settings" && <SpaceSettings space={space} />}
      {view === "conversations" && (
        <AboveKeyboard>
          <ScrollView
            ref={list}
            style={styles.whole}
            contentContainerStyle={styles.body}
            keyboardShouldPersistTaps="handled"
            refreshControl={
              <RefreshControl refreshing={threads.isRefetching} onRefresh={() => void threads.refetch()} />
            }
          >
            {threads.isError && <Notice tone="danger">{failure(threads.error)}</Notice>}
            {threads.isPending && <SkeletonRows />}
            {threads.data?.length === 0 && (
              <View style={styles.none}>
                <Icon name="chat" color={theme.accent} size={36} />
                <Text style={[styles.title, { color: theme.text }]}>{t("empty.title")}</Text>
                {space.role !== "viewer" && <Note>{t("audience.spaceAbout")}</Note>}
              </View>
            )}
            {threads.data?.map((x) => (
              <Line key={x.id} thread={x} onOpen={() => open(x.id)} />
            ))}
          </ScrollView>
          <View style={styles.write}>
            {space.role === "viewer" ? (
              <Note>{t("onlyRead")}</Note>
            ) : (
              <WriteInSpace space={space} onSent={open} />
            )}
          </View>
        </AboveKeyboard>
      )}
    </SafeAreaView>
  );
}

function Line({ thread, onOpen }: { thread: SpaceThread; onOpen: () => void }) {
  const t = useTranslations("shared.spaces");
  const format = useFormatter();
  const theme = useTheme();
  const who = `${thread.people.join(", ")} · ${format.relativeTime(new Date(thread.updated_at), Date.now())}`;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={[thread.title, thread.unread && t("new"), who].filter(Boolean).join(", ")}
      onPress={onOpen}
      style={({ pressed }) => [
        styles.card,
        { borderColor: theme.line, backgroundColor: theme.surface, opacity: pressed ? 0.75 : 1 },
      ]}
    >
      <View style={[styles.dot, { backgroundColor: thread.unread ? theme.accent : "transparent" }]} />
      <View style={styles.words}>
        <Text
          numberOfLines={1}
          style={[styles.title, { color: theme.text, fontWeight: thread.unread ? "700" : "500" }]}
        >
          {thread.title}
        </Text>
        {thread.last && thread.last !== thread.title && (
          <Text numberOfLines={1} style={[styles.last, { color: theme.muted }]}>
            {thread.last}
          </Text>
        )}
        <Note>{who}</Note>
      </View>
      {thread.automatic && <Icon name="bolt" color={theme.accent} size={16} />}
      {thread.told && <Icon name="bell" color={theme.muted} size={16} />}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  whole: { flex: 1 },
  body: { padding: 16, gap: 10 },
  write: { paddingHorizontal: 12, paddingBottom: 8 },
  none: { alignItems: "center", gap: 8, paddingVertical: 40, paddingHorizontal: 16 },
  card: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    borderWidth: 1,
    borderRadius: 16,
    padding: 14,
  },
  words: { flex: 1, gap: 2 },
  title: { fontSize: 16, fontWeight: "600" },
  last: { fontSize: 14 },
  dot: { width: 8, height: 8, borderRadius: 4 },
});
