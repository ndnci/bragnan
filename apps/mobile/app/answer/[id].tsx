/**
 * One answer on the whole screen, what was asked above it as a message, and the way to the other questions
 * of its topic, under the thumb.
 */
import { useEffect, useRef, useState } from "react";
import { I18nManager, Pressable, ScrollView, StyleSheet, View, type HostInstance } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { SafeAreaView } from "react-native-safe-area-context";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { applyEvent, emptyRun, follow, isTerminal, type RunView } from "@bragnan/client";
import { topicWays, WAYS } from "@bragnan/client/topic";
import { handedBy } from "@bragnan/client/urgent";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "@/ui/answer/context";
import { CopyAnswer } from "@/ui/answer/CopyAnswer";
import { Icon } from "@/ui/icons";
import { Note } from "@/ui/kit";
import { Markdown } from "@/ui/Markdown";
import { Sent } from "@/ui/pictures";
import { Asked } from "@/ui/run/Bubble";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function AnswerScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("shared.reading");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const sheet = useRef<HostInstance>(null);
  const request = useQuery({
    queryKey: ["request", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } })),
  });
  const topic = useQuery({
    queryKey: ["topic", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/topic", { params: { path: { id } } })),
    // From one to the next, the topic stays in sight.
    placeholderData: (before) => before,
  });
  const view = useAnswer(id);
  const requests = topic.data?.requests ?? [];
  const at = requests.findIndex((r) => r.run_id === id);
  const ways = topicWays(requests, id);
  /** What is read in its place if it is deleted. */
  const beside = ways?.next ?? ways?.previous;
  return (
    <SafeAreaView edges={["bottom"]} style={[styles.whole, { backgroundColor: theme.bg }]}>
      <Stack.Screen options={{ title: topic.data?.title ?? "" }} />
      <ScrollView key={id} contentContainerStyle={styles.page}>
        {request.data?.question && (
          <Asked
            id={id}
            busy={!view || !isTerminal(view.phase)}
            handedBy={handedBy(request.data)}
            onDeleted={() => (beside ? router.setParams({ id: beside.run_id }) : router.back())}
          >
            {request.data.question}
          </Asked>
        )}
        <Sent runId={id} />
        {!view || !isTerminal(view.phase) ? (
          <SkeletonRows />
        ) : view.text ? (
          <View ref={sheet} collapsable={false} style={[styles.sheet, { backgroundColor: theme.surface }]}>
            {/* Read here; what a form of it says is sent from the conversation. */}
            <AnswerValues id={id} ask={() => router.back()} asking={false} written>
              <Markdown source={view.text} writing={false} />
            </AnswerValues>
          </View>
        ) : (
          <Note>{t("none")}</Note>
        )}
      </ScrollView>
      <View style={[styles.bar, { borderColor: theme.line, backgroundColor: theme.surface }]}>
        {requests.length > 1 && at >= 0 && (
          <View style={styles.ways}>
            {WAYS.map((way) => {
              const to = ways?.[way];
              return (
                <Pressable
                  key={way}
                  accessibilityRole="button"
                  accessibilityLabel={t(way)}
                  accessibilityHint={
                    to ? undefined : t(way === "first" || way === "previous" ? "noPrevious" : "noNext")
                  }
                  accessibilityState={{ disabled: !to }}
                  disabled={!to}
                  onPress={() => to && router.setParams({ id: to.run_id })}
                  style={[
                    styles.way,
                    { opacity: to ? 1 : 0.3 },
                    I18nManager.isRTL && { transform: [{ scaleX: -1 }] },
                  ]}
                >
                  <Icon name={way} color={theme.text} size={24} />
                </Pressable>
              );
            })}
            <Text style={[styles.at, { color: theme.muted }]}>
              {t("position", { at: at + 1, count: requests.length })}
            </Text>
          </View>
        )}
        <View style={styles.copy}>
          {view?.text ? <CopyAnswer id={id} text={view.text} sheet={() => sheet.current} /> : null}
        </View>
      </View>
    </SafeAreaView>
  );
}

/** A request read from its beginning, as it is now. */
function useAnswer(id: string): RunView | null {
  const { session, streaming } = useApp();
  const [read, setRead] = useState<{ id: string; view: RunView } | null>(null);
  useEffect(() => {
    if (!session) return;
    const ctl = new AbortController();
    let view = emptyRun;
    void follow(
      `${session.instance.url}/api/v1/runs/${id}/events/stream`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        view = applyEvent(view, e.event, e.data);
        if (isTerminal(view.phase)) setRead({ id, view });
      },
      { f: streaming, signal: ctl.signal, stop: () => isTerminal(view.phase) },
    ).catch(() => undefined);
    return () => ctl.abort();
  }, [id, session, streaming]);
  return read?.id === id ? read.view : null;
}

const styles = StyleSheet.create({
  whole: { flex: 1 },
  page: { padding: 16, paddingBottom: 32, gap: 14 },
  sheet: { padding: 14, borderRadius: 16 },
  bar: {
    flexDirection: "row",
    alignItems: "center",
    borderTopWidth: StyleSheet.hairlineWidth,
    paddingHorizontal: 8,
  },
  ways: { flexDirection: "row", alignItems: "center" },
  way: { width: 44, height: 48, alignItems: "center", justifyContent: "center" },
  at: { marginStart: 6, fontSize: 13, fontVariant: ["tabular-nums"] },
  copy: { flex: 1, alignItems: "flex-end", minHeight: 48, justifyContent: "center" },
});
