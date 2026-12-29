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
import { stagesOf } from "@bragnan/client/stages";
import { subjectOf } from "@bragnan/client/tools";
import { topicWays, WAYS } from "@bragnan/client/topic";
import { handedBy } from "@bragnan/client/urgent";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "@/ui/answer/context";
import { CopyAnswer } from "@/ui/answer/CopyAnswer";
import { ReportAnswer } from "@/ui/answer/ReportAnswer";
import { Icon } from "@/ui/icons";
import { useFailure } from "@/ui/failure";
import { Note, Notice } from "@/ui/kit";
import { Markdown } from "@/ui/Markdown";
import { Sent } from "@/ui/pictures";
import { Asked } from "@/ui/run/Bubble";
import { RunHeld, RunNow } from "@/ui/run/RunNow";
import { RunSteps } from "@/ui/run/RunSteps";
import { Checked } from "@/ui/run/Checked";
import { WorkLog } from "@/ui/run/WorkLog";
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
  const stages = view ? stagesOf(view, subjectOf) : [];
  const failure = useFailure();
  const [failed, setFailed] = useState<string | null>(null);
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
        {failed && <Notice tone="danger">{failed}</Notice>}
        {view && isTerminal(view.phase) && (
          <View key={id}>
            <WorkLog view={view} done />
            <Checked check={view.check} done />
          </View>
        )}
        {!view ? (
          <SkeletonRows />
        ) : !isTerminal(view.phase) ? (
          // Still at work, from the one that handed work to it or beside it in its topic: what it is doing.
          <>
            <RunNow
              key={id}
              runId={id}
              view={view}
              stages={stages}
              stopping={false}
              onError={(e) => setFailed(failure(e))}
            />
            <RunHeld runId={id} view={view} />
            <RunSteps runId={id} stages={stages} steps={view.steps} />
            <WorkLog key={`${id}-work`} view={view} done={false} />
            <Checked key={`${id}-check`} check={view.check} done={false} />
          </>
        ) : view.text ? (
          <View ref={sheet} collapsable={false} style={[styles.sheet, { backgroundColor: theme.surface }]}>
            {/* Read here; what a form of it says is sent from the conversation. */}
            <AnswerValues id={id} ask={() => router.back()} asking={false} written over>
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
          {view?.text && isTerminal(view.phase) ? (
            <>
              <ReportAnswer key={id} text={view.text} />
              <CopyAnswer id={id} text={view.text} sheet={() => sheet.current} />
            </>
          ) : null}
        </View>
      </View>
    </SafeAreaView>
  );
}

/** A request read from its beginning, as it is now, and followed while it is at work. */
function useAnswer(id: string): RunView | null {
  const { session, streaming } = useApp();
  const [read, setRead] = useState<{ id: string; view: RunView } | null>(null);
  useEffect(() => {
    if (!session) return;
    const ctl = new AbortController();
    let view = emptyRun;
    let soon: ReturnType<typeof setTimeout> | undefined;
    const show = () => {
      soon = undefined;
      setRead({ id, view });
    };
    void follow(
      `${session.instance.url}/api/v1/runs/${id}/events/stream`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        view = applyEvent(view, e.event, e.data);
        // What it already did comes all at once: shown as it is now, not lived again.
        if (isTerminal(view.phase)) {
          clearTimeout(soon);
          show();
        } else soon ??= setTimeout(show, 200);
      },
      { f: streaming, signal: ctl.signal, stop: () => isTerminal(view.phase) },
    ).catch(() => undefined);
    return () => {
      ctl.abort();
      clearTimeout(soon);
    };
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
  copy: {
    flex: 1,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "flex-end",
    minHeight: 48,
    gap: 4,
  },
});
