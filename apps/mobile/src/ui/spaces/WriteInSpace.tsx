/** The message box of the conversation, for what everybody in a shared space reads (ADR-0271): a new one, or `thread`. */
import { useRef, useState, type ComponentRef } from "react";
import { Keyboard, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { forget } from "@/attach";
import type { Said, Space } from "@/spaces";
import { useApi, useApp } from "@/state";
import { useVoice } from "@/voice";
import { Composer } from "../composer/Composer";
import { bodyOf, emptyMessage, uploadAll, useUsual, useWritten } from "../composer/message";
import type { Pane } from "../composer/More";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { useTheme } from "../theme";
import { useVoiceChoices, VoiceFirst } from "../VoiceFirst";
import { Text, type TextInput } from "@/ui/Text";

export function WriteInSpace({
  space,
  thread,
  working,
  onSent,
}: {
  space: Space;
  thread?: string;
  /** The person's own request that is not over: what is written adds to it, and it can be stopped. */
  working?: Said;
  /** The conversation it was written in. */
  onSent?: (thread: string) => void;
}) {
  const t = useTranslations("shared");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const qc = useQueryClient();
  const { session } = useApp();
  const failure = useFailure();
  const input = useRef<ComponentRef<typeof TextInput>>(null);
  const [message, setMessage] = useWritten(useUsual());
  const [pane, setPane] = useState<Pane | null>(null);
  const [sending, setSending] = useState(false);
  const [uploading, setUploading] = useState<number | null>(null);
  const [stopping, setStopping] = useState<string | null>(null);
  const [told, setTold] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const awaited = working?.status === "waiting_user";
  const settings = useVoiceChoices();
  const voice = useVoice(
    settings.data?.mode ?? "system",
    settings.data?.system_told ?? false,
    session,
    (words) => {
      if (words) setMessage((m) => ({ ...m, text: [m.text.trimEnd(), words].filter(Boolean).join(" ") }));
    },
  );

  const send = async () => {
    const text = message.text.trim();
    const { items } = message.draft;
    if (!session || sending || (!text && items.length === 0)) return;
    setError(null);
    setTold(null);
    Keyboard.dismiss();
    setSending(true);
    try {
      if (working) {
        if (!text) return;
        await unwrap(
          api.POST("/api/v1/runs/{id}/steer", {
            params: { path: { id: working.run_id } },
            body: { text },
          }),
        );
        setMessage((m) => ({ ...m, text: "" }));
        setTold(t(awaited ? "run.saidInstead" : "run.steered"));
        return;
      }
      const attachments = await uploadAll(session, message.draft, setUploading, space.id);
      const { run } = await unwrap(
        api.POST("/api/v1/runs", {
          body: {
            ...bodyOf(message, attachments, (name) => t("composer.attachments.see", { name })),
            workspace_id: space.id,
            thread_id: thread,
            shared: !thread,
          },
        }),
      );
      setMessage(emptyMessage);
      forget(items.map((i) => i.file));
      void qc.invalidateQueries({ queryKey: ["threads"] });
      if (run.thread_id) onSent?.(run.thread_id);
    } catch (e) {
      setError(failure(e));
    } finally {
      setSending(false);
    }
  };

  const stop = async () => {
    if (!working) return;
    setStopping(working.run_id);
    try {
      await unwrap(api.POST("/api/v1/runs/{id}/cancel", { params: { path: { id: working.run_id } } }));
    } catch (e) {
      setStopping(null);
      setError(failure(e));
    }
  };

  const everybody = t("spaces.audience.space", { name: space.name });
  return (
    <View style={styles.box}>
      <View
        accessible
        accessibilityLabel={`${t("spaces.audience.who")} ${everybody}`}
        style={[styles.audience, { borderColor: theme.accent, backgroundColor: theme.surface }]}
      >
        <Icon name="people" color={theme.accent} size={15} />
        <Text numberOfLines={1} style={[styles.who, { color: theme.accent }]}>
          {everybody}
        </Text>
      </View>
      <Composer
        input={input}
        message={message}
        pane={pane}
        onPane={setPane}
        onChange={(change) => {
          setError(null);
          setMessage(change);
        }}
        onSend={() => void send()}
        onStop={() => void stop()}
        together
        accepting={null}
        hurrying={null}
        apart={false}
        busy={!!working}
        awaited={awaited}
        stopping={!!working && stopping === working.run_id}
        sending={sending}
        uploading={uploading}
        told={working ? told : null}
        error={error}
        voice={voice}
        onTalk={() => {
          Keyboard.dismiss();
          voice.start({ pauses: false });
        }}
        onOpen={(request) => router.push({ pathname: "/answer/[id]", params: { id: request.run_id } })}
      />
      <VoiceFirst voice={voice} />
    </View>
  );
}

const styles = StyleSheet.create({
  box: { gap: 6 },
  audience: {
    alignSelf: "flex-start",
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    maxWidth: "100%",
    borderWidth: 1,
    borderRadius: 999,
    paddingHorizontal: 10,
    paddingVertical: 4,
  },
  who: { fontSize: 13, flexShrink: 1 },
});
