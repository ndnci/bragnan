/**
 * Talking to the assistant: type or hold to talk, follow the answer as it streams, see the actions
 * it takes and answer its approvals; answers are read aloud when the person chose so. Several
 * requests go on at once: their cards (ADR-0094) bring each one back here.
 */
import { useCallback, useEffect, useRef, useState, type ComponentRef } from "react";
import {
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { RecordingPresets, useAudioRecorder } from "expo-audio";
import { fetch as streamingFetch } from "expo/fetch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import {
  applyEvent,
  approvalBatches,
  emptyRun,
  follow,
  isTerminal,
  refusedByRole,
  spokenText,
  type RunView,
  type StreamingFetch,
} from "@bragnan/client";
import { spokenCode } from "@bragnan/client/views";
import { useCards, useInFront, type Opened } from "@/board";
import { speak, startRecording, transcribe } from "@/native";
import { useApi, useApp } from "@/state";
import { AnswerCard } from "@/ui/AnswerCard";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { Helpers } from "@/ui/Helpers";
import { PrivateChip, PrivateStart, type Private } from "@/ui/PrivateTalk";
import { TopicNote } from "@/ui/TopicNote";
import { Button, Note } from "@/ui/kit";
import { RequestPill, TopicChip } from "@/ui/RequestCards";
import { useTheme } from "@/ui/theme";

interface Turn {
  runId: string;
  text: string;
  view: RunView;
}

/** Requests of a topic shown when its card is opened; the others are in the web app. */
const SHOWN = 10;

export default function Chat() {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const theme = useTheme();
  const locale = useLocale();
  const api = useApi();
  const { session, instance } = useApp();
  const [turns, setTurns] = useState<Turn[]>([]);
  const [draft, setDraft] = useState("");
  const [conversation, setConversation] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [voice, setVoice] = useState<"idle" | "listening" | "transcribing">("idle");
  const [error, setError] = useState<string | null>(null);
  const recorder = useAudioRecorder(RecordingPresets.HIGH_QUALITY);
  const scroll = useRef<ComponentRef<typeof ScrollView>>(null);
  const follows = useRef(new Map<string, AbortController>());
  /** The topic whose card was opened: the next message goes on with it. */
  const [held, setHeld] = useState<{ id: string; title: string } | null>(null);
  /** What is written goes to a private conversation (ADR-0118). */
  const [secret, setSecret] = useState<Private | null>(null);
  const qc = useQueryClient();
  const inFront = useInFront();
  const cards = useCards(inFront);
  /** Answers already said to be read. */
  const seen = useRef(new Set<string>());
  /** Counts what was opened: a card that answers late does not replace the one opened after it. */
  const opened = useRef(0);

  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const settings = useQuery({
    queryKey: ["voice", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/voice/settings")),
  });
  const mode = settings.data?.mode ?? "system";

  useEffect(() => {
    const all = follows.current;
    return () => all.forEach((c) => c.abort());
  }, []);

  const followRun = useCallback(
    (runId: string, aloud = true) => {
      if (!session) return;
      const ctl = new AbortController();
      follows.current.set(runId, ctl);
      let view = emptyRun;
      void follow(
        `${session.instance.url}/api/v1/runs/${runId}/events/stream`,
        async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
        (e) => {
          view = applyEvent(view, e.event, e.data);
          const next = view;
          setTurns((ts) => ts.map((x) => (x.runId === runId ? { ...x, view: next } : x)));
        },
        {
          f: streamingFetch as unknown as StreamingFetch,
          signal: ctl.signal,
          stop: () => isTerminal(view.phase),
        },
      ).finally(() => {
        // The same request may have been opened again meanwhile.
        if (follows.current.get(runId) === ctl) follows.current.delete(runId);
        const s = settings.data;
        if (aloud && !ctl.signal.aborted && view.phase === "succeeded" && view.text && s?.speak_replies) {
          void speak(
            spokenText(view.text, t("codeOmitted"), spokenCode),
            s.mode,
            session,
            locale,
            s.rate ?? 1,
          );
        }
      });
    },
    [session, settings.data, locale, t],
  );

  const over = turns
    .filter((x) => isTerminal(x.view.phase))
    .map((x) => x.runId)
    .join();
  useEffect(() => {
    if (!inFront || !over) return;
    const fresh = over.split(",").filter((id) => !seen.current.has(id));
    if (fresh.length === 0) return;
    fresh.forEach((id) => seen.current.add(id));
    void Promise.all(
      fresh.map((id) =>
        unwrap(api.POST("/api/v1/runs/{id}/seen", { params: { path: { id } } })).catch(
          // Not said (offline): the next time it is in front says it.
          () => seen.current.delete(id),
        ),
      ),
    ).then(() => qc.invalidateQueries({ queryKey: ["board"] }));
  }, [api, qc, inFront, over]);

  /** A failure in words: the role of the person says no in their language. */
  const said = (e: unknown) => (refusedByRole(e) ? tc("role") : e instanceof Error ? e.message : String(e));

  /** Leaves what is on screen, which goes on by itself, for something else. */
  const leave = () => {
    opened.current++;
    follows.current.forEach((c) => c.abort());
    follows.current.clear();
    setConversation(null);
    setHeld(null);
    setSecret(null);
    setTurns([]);
    setError(null);
  };

  const openCard = async (card: Opened) => {
    leave();
    const mine = opened.current;
    setConversation(card.conversation_id);
    // It goes on as it began: private.
    setSecret((card.private?.how as Private | undefined) ?? null);
    setHeld(card.context_id ? { id: card.context_id, title: card.title } : null);
    try {
      const topic = await unwrap(
        api.GET("/api/v1/runs/{id}/topic", { params: { path: { id: card.run_id } } }),
      );
      if (opened.current !== mine) return;
      const shown = topic.requests.slice(-SHOWN);
      setTurns(shown.map((r) => ({ runId: r.run_id, text: r.question, view: emptyRun })));
      for (const r of shown) followRun(r.run_id, !isTerminal(r.status as RunView["phase"]));
      setTimeout(() => scroll.current?.scrollToEnd({ animated: false }), 300);
    } catch (e) {
      if (opened.current === mine) setError(said(e));
    }
  };

  const send = async (text: string) => {
    const body = text.trim();
    if (!body || sending) return;
    setSending(true);
    setError(null);
    try {
      const created = await unwrap(
        api.POST("/api/v1/runs", {
          body: {
            text: body,
            conversation_id: conversation ?? undefined,
            near_context_id: held?.id,
            private: secret ?? undefined,
          },
        }),
      );
      setConversation(created.run.conversation_id);
      setDraft("");
      setTurns((ts) => [...ts, { runId: created.run.id, text: body, view: emptyRun }].slice(-30));
      followRun(created.run.id);
      setTimeout(() => scroll.current?.scrollToEnd({ animated: true }), 50);
    } catch (e) {
      setError(said(e));
    } finally {
      setSending(false);
    }
  };

  const stop = async (runId: string) => {
    await unwrap(api.POST("/api/v1/runs/{id}/cancel", { params: { path: { id: runId } } })).catch(
      () => undefined,
    );
  };

  const talkStart = async () => {
    if (!(await startRecording(recorder))) {
      setError(t("micDenied"));
      return;
    }
    setVoice("listening");
  };
  const talkEnd = async () => {
    if (voice !== "listening" || !session) return;
    setVoice("transcribing");
    try {
      const text = await transcribe(recorder, session, locale);
      if (text) await send(text);
    } catch (e) {
      setError(said(e));
    } finally {
      setVoice("idle");
    }
  };

  const last = turns[turns.length - 1];
  const busy = last && !isTerminal(last.view.phase);
  const current = cards.find((c) => turns.some((x) => x.runId === c.run_id))?.id ?? null;

  return (
    <SafeAreaView edges={["left", "right"]} style={[styles.fill, { backgroundColor: theme.bg }]}>
      <KeyboardAvoidingView style={styles.fill} behavior={Platform.OS === "ios" ? "padding" : undefined}>
        <ScrollView ref={scroll} contentContainerStyle={styles.list} keyboardShouldPersistTaps="handled">
          {turns.length === 0 && (
            <Text accessibilityRole="header" style={[styles.hello, { color: theme.text }]}>
              {t("hello", { name: me.data?.user.first_name ?? me.data?.user.display_name ?? "" })}
            </Text>
          )}
          {turns.map((turn) => (
            <View key={turn.runId} style={styles.turn}>
              <Text style={[styles.mine, { backgroundColor: theme.accent, color: theme.accentText }]}>
                {turn.text}
              </Text>
              <AnswerCard
                id={turn.runId}
                text={turn.view.text}
                steps={turn.view.steps}
                done={isTerminal(turn.view.phase)}
                ask={(answer) => void send(answer)}
                asking={sending || !!busy}
              />
              {turn.view.steps.some((s) => s.tool === "delegate") && (
                <Helpers runId={turn.runId} busy={!isTerminal(turn.view.phase)} />
              )}
              {approvalBatches(turn.view.approvals).map((asked) => (
                <ApprovalCard key={asked[0].id} asked={asked} />
              ))}
              {turn.view.phase === "paused" && turn.view.limit ? (
                <AtLimit runId={turn.runId} limit={turn.view.limit} />
              ) : (
                !isTerminal(turn.view.phase) && (
                  <View style={styles.status}>
                    <Note>{turn.view.phase === "waiting_user" ? t("waiting") : t("working")}</Note>
                    <Button kind="plain" label={t("stop")} onPress={() => void stop(turn.runId)} />
                  </View>
                )
              )}
              {turn.view.filed && <TopicNote runId={turn.runId} filed={turn.view.filed} onMoved={setHeld} />}
              {turn.view.phase === "failed" && (
                <Note tone="danger">{t("failed", { error: turn.view.error ?? "" })}</Note>
              )}
              {turn.view.phase === "cancelled" && <Note>{t("cancelled")}</Note>}
            </View>
          ))}
          {error && <Note tone="danger">{error}</Note>}
        </ScrollView>

        <RequestPill cards={cards} current={current} onOpen={(c) => void openCard(c)} onNew={leave} />
        <View style={[styles.composer, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          {secret && <PrivateChip how={secret} conversation={conversation} onLeave={leave} />}
          {held && <TopicChip title={held.title} onLeave={() => setHeld(null)} />}
          <TextInput
            accessibilityLabel={t("placeholder")}
            placeholder={t("placeholder")}
            placeholderTextColor={theme.muted}
            value={draft}
            onChangeText={setDraft}
            multiline
            maxLength={20_000}
            style={[styles.input, { color: theme.text }]}
          />
          <View style={styles.actions}>
            {mode === "system" ? (
              <View style={styles.hint}>
                <Note>{t("dictate")}</Note>
              </View>
            ) : (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={t("talk")}
                accessibilityState={{ busy: voice !== "idle" }}
                onPressIn={() => void talkStart()}
                onPressOut={() => void talkEnd()}
                style={[styles.talk, { borderColor: theme.accent }]}
              >
                <Text style={{ color: theme.accent }}>
                  {voice === "listening"
                    ? t("listening")
                    : voice === "transcribing"
                      ? t("transcribing")
                      : t("talk")}
                </Text>
              </Pressable>
            )}
            <View style={styles.right}>
              {!secret && (
                <PrivateStart
                  onStart={(how) => {
                    leave();
                    setSecret(how);
                  }}
                />
              )}
              {turns.length > 0 && <Button kind="plain" label={t("newTopic")} onPress={leave} />}
              <Button
                label={t("send")}
                busy={sending}
                disabled={!draft.trim()}
                onPress={() => void send(draft)}
              />
            </View>
          </View>
        </View>
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  list: { padding: 16, gap: 16 },
  hello: { fontSize: 22, fontWeight: "600", marginTop: 24 },
  turn: { gap: 8 },
  mine: {
    alignSelf: "flex-end",
    borderRadius: 14,
    paddingHorizontal: 12,
    paddingVertical: 8,
    fontSize: 16,
    maxWidth: "85%",
  },
  status: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
  composer: { borderTopWidth: StyleSheet.hairlineWidth, padding: 10, gap: 8 },
  input: { minHeight: 44, maxHeight: 140, fontSize: 16 },
  actions: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 8 },
  hint: { flex: 1 },
  right: { flexDirection: "row", gap: 8, flexShrink: 0 },
  talk: {
    minHeight: 44,
    borderWidth: 1,
    borderRadius: 22,
    paddingHorizontal: 14,
    justifyContent: "center",
    flexShrink: 1,
  },
});

/**
 * A request that waits at a limit with what it found (ADR-0098): more of the instance's limits,
 * or its conclusion now. A budget or a time of its own is changed in the web app.
 */
function AtLimit({ runId, limit }: { runId: string; limit: string }) {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const api = useApi();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const own = ["request_budget", "cost_unknown", "time_limit"].includes(limit);
  const act = (call: () => Promise<unknown>) => {
    setBusy(true);
    setFailed(false);
    void call()
      .catch(() => setFailed(true))
      .finally(() => setBusy(false));
  };
  return (
    <View style={{ gap: 8 }}>
      <Note>{t(own ? "atLimitOwn" : "atLimit")}</Note>
      <View style={styles.status}>
        {!own && (
          <Button
            kind="plain"
            label={t("more")}
            disabled={busy}
            onPress={() =>
              act(() =>
                unwrap(
                  api.PATCH("/api/v1/runs/{id}/limits", {
                    params: { path: { id: runId } },
                    body: { more: true },
                  }),
                ),
              )
            }
          />
        )}
        <Button
          kind="plain"
          label={t("conclude")}
          disabled={busy}
          onPress={() =>
            act(() => unwrap(api.POST("/api/v1/runs/{id}/conclude", { params: { path: { id: runId } } })))
          }
        />
      </View>
      {failed && <Note tone="danger">{tc("error")}</Note>}
    </View>
  );
}
