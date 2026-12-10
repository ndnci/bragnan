/**
 * Talking to the assistant: type or hold to talk, follow the answer as it streams, see the actions
 * it takes and answer its approvals; answers are read aloud when the person chose so.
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
import { useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { applyEvent, emptyRun, isTerminal, type RunView } from "@/lib/run";
import { follow, type StreamingFetch } from "@/lib/sse";
import { speak, startRecording, transcribe } from "@/native";
import { useApi, useApp } from "@/state";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { Button, Note } from "@/ui/kit";
import { useTheme } from "@/ui/theme";

interface Turn {
  runId: string;
  text: string;
  view: RunView;
}

export default function Chat() {
  const t = useTranslations("chat");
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
    (runId: string) => {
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
        follows.current.delete(runId);
        const s = settings.data;
        if (view.phase === "succeeded" && view.text && s?.speak_replies) {
          void speak(view.text, s.mode, session, locale, s.rate ?? 1);
        }
      });
    },
    [session, settings.data, locale],
  );

  const send = async (text: string) => {
    const body = text.trim();
    if (!body || sending) return;
    setSending(true);
    setError(null);
    try {
      const created = await unwrap(
        api.POST("/api/v1/runs", { body: { text: body, conversation_id: conversation ?? undefined } }),
      );
      setConversation(created.run.conversation_id);
      setDraft("");
      setTurns((ts) => [...ts, { runId: created.run.id, text: body, view: emptyRun }].slice(-30));
      followRun(created.run.id);
      setTimeout(() => scroll.current?.scrollToEnd({ animated: true }), 50);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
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
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setVoice("idle");
    }
  };

  const last = turns[turns.length - 1];
  const busy = last && !isTerminal(last.view.phase);

  return (
    <SafeAreaView edges={["left", "right"]} style={[styles.fill, { backgroundColor: theme.bg }]}>
      <KeyboardAvoidingView style={styles.fill} behavior={Platform.OS === "ios" ? "padding" : undefined}>
        <ScrollView ref={scroll} contentContainerStyle={styles.list} keyboardShouldPersistTaps="handled">
          {turns.length === 0 && (
            <Text accessibilityRole="header" style={[styles.hello, { color: theme.text }]}>
              {t("hello", { name: me.data?.user.display_name ?? "" })}
            </Text>
          )}
          {turns.map((turn) => (
            <View key={turn.runId} style={styles.turn}>
              <Text style={[styles.mine, { backgroundColor: theme.accent, color: theme.accentText }]}>
                {turn.text}
              </Text>
              {turn.view.steps.map((s) => (
                <Text key={s.id} style={[styles.step, { color: theme.muted }]}>
                  {s.title}
                  {s.summary ? ` · ${s.summary}` : ""}
                </Text>
              ))}
              {turn.view.approvals.map((a) => (
                <ApprovalCard key={a.id} a={a} />
              ))}
              {turn.view.text ? (
                <Text selectable style={[styles.answer, { color: theme.text }]}>
                  {turn.view.text}
                </Text>
              ) : null}
              {!isTerminal(turn.view.phase) && (
                <View style={styles.status}>
                  <Note>{turn.view.phase === "waiting_user" ? t("waiting") : t("working")}</Note>
                  <Button kind="plain" label={t("stop")} onPress={() => void stop(turn.runId)} />
                </View>
              )}
              {turn.view.phase === "failed" && (
                <Note tone="danger">{t("failed", { error: turn.view.error ?? "" })}</Note>
              )}
              {turn.view.phase === "cancelled" && <Note>{t("cancelled")}</Note>}
            </View>
          ))}
          {error && <Note tone="danger">{error}</Note>}
        </ScrollView>

        <View style={[styles.composer, { borderColor: theme.line, backgroundColor: theme.surface }]}>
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
              <Note>{t("dictate")}</Note>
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
              {conversation && !busy && (
                <Button
                  kind="plain"
                  label={t("newTopic")}
                  onPress={() => {
                    setConversation(null);
                    setTurns([]);
                  }}
                />
              )}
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
  step: { fontSize: 13 },
  answer: { fontSize: 16, lineHeight: 23 },
  status: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
  composer: { borderTopWidth: StyleSheet.hairlineWidth, padding: 10, gap: 8 },
  input: { minHeight: 44, maxHeight: 140, fontSize: 16 },
  actions: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 8 },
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
