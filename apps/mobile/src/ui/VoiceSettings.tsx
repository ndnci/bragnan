/** How the person talks with the assistant: what hears and reads, and whether it goes on by itself. */
import { useState } from "react";
import { View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { hasVoice, providerName } from "@bragnan/client/providers";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Note, Notice, Row, Title, Toggle } from "./kit";
import { Pick } from "./Pick";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

type Settings = Schemas["VoiceSettings"];

const MODES = ["system", "local", "provider"] as const;

export function VoiceSettings() {
  const t = useTranslations("settings");
  const tc = useTranslations("common");
  const tv = useTranslations("shared.voice");
  const chat = useTranslations("chat");
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["settings", instance?.id, "voice"];
  const voice = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/voice/settings")) });
  const providers = useQuery({
    queryKey: ["providers", instance?.id],
    queryFn: async () => {
      const [all, catalog] = await Promise.all([
        unwrap(api.GET("/api/v1/providers")),
        unwrap(api.GET("/api/v1/providers/catalog")),
      ]);
      return all
        .filter((p) => hasVoice(p, catalog))
        .map((p) => ({ value: p.id, label: providerName(p, catalog, t("voiceMode.local")) }));
    },
  });
  const save = useMutation({
    mutationFn: (change: Partial<Settings>) => {
      const { local_available: _, system_told: __, ...current } = voice.data!;
      return unwrap(api.PUT("/api/v1/voice/settings", { body: { ...current, ...change } }));
    },
    onSuccess: () =>
      Promise.all([
        qc.invalidateQueries({ queryKey: key }),
        // What the home screen listens with.
        qc.invalidateQueries({ queryKey: ["voice", instance?.id] }),
      ]),
  });
  /** `provider`, until it is said which one. */
  const [asked, setAsked] = useState(false);
  const v = voice.data;
  if (!v) return null;

  const able = providers.data ?? [];
  const mode = asked ? "provider" : v.mode;
  const change = (to: Settings["mode"], provider_id: string | null) => {
    setAsked(false);
    // Models and voices belong to a mode, and to a provider.
    save.mutate({ mode: to, provider_id, stt_model: null, tts_model: null, voice: null });
  };
  const choose = (to: Settings["mode"]) => {
    if (to === v.mode) return setAsked(false);
    if (to !== "provider") return change(to, null);
    if (able.length === 1) return change(to, able[0]!.value);
    setAsked(true);
  };
  const hint = {
    system: chat("voicePrivacy"),
    local: tv("localHint"),
    provider: providers.data?.length === 0 ? tv("providerMissing") : tv("providerHint"),
  };
  return (
    <>
      <Title>{t("voice")}</Title>
      <View accessibilityRole="radiogroup">
        {MODES.filter((m) => m !== "local" || v.local_available).map((m) => {
          const off = m === "provider" && able.length === 0 && v.mode !== m;
          return (
            <Row
              key={m}
              onPress={off || save.isPending ? undefined : () => choose(m)}
              accessibilityLabel={[t(`voiceMode.${m}`), hint[m]].filter(Boolean).join(". ")}
            >
              <View style={{ flex: 1, gap: 2, opacity: off ? 0.6 : 1 }}>
                <Text style={{ color: theme.text, fontSize: 16 }}>{t(`voiceMode.${m}`)}</Text>
                {hint[m] && <Note>{hint[m]}</Note>}
              </View>
              <Text accessibilityElementsHidden style={{ color: theme.accent, fontSize: 18 }}>
                {mode === m ? "●" : "○"}
              </Text>
            </Row>
          );
        })}
      </View>
      {mode === "provider" && able.length > 1 && (
        <Pick
          label={tv("provider")}
          options={able}
          chosen={v.provider_id ? [v.provider_id] : []}
          onChange={([id]) => id && change("provider", id)}
        />
      )}
      {save.isError && <Notice tone="danger">{tc("error")}</Notice>}
      <Row>
        <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{t("speakReplies")}</Text>
        <Toggle
          label={t("speakReplies")}
          value={v.speak_replies}
          disabled={save.isPending}
          // It cannot go on by itself without reading its answers.
          onChange={(on) => save.mutate({ speak_replies: on, conversation: on && v.conversation })}
        />
      </Row>
      <Row>
        <View style={{ flex: 1, gap: 2 }}>
          <Text style={{ color: theme.text, fontSize: 16 }}>{tv("conversation")}</Text>
          <Note>{tv(v.speak_replies ? "conversationHint" : "conversationNeeds")}</Note>
        </View>
        <Toggle
          label={tv("conversation")}
          value={v.speak_replies && v.conversation}
          disabled={!v.speak_replies || save.isPending}
          onChange={(on) => save.mutate({ conversation: on })}
        />
      </Row>
    </>
  );
}
