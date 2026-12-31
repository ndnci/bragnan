/** How the person talks with the assistant: what writes down what they say, what reads the answers, and whether it goes on. */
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
/** `instance`: what the administrators chose for everyone. */
type Way = Settings["mode"] | "instance";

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
      const { local_available: _, system_told: __, everyone: ___, ...current } = voice.data!;
      return unwrap(api.PUT("/api/v1/voice/settings", { body: { ...current, ...change } }));
    },
    onSuccess: () =>
      Promise.all([
        qc.invalidateQueries({ queryKey: key }),
        // What the home screen listens with.
        qc.invalidateQueries({ queryKey: ["voice", instance?.id] }),
      ]),
  });
  const v = voice.data;
  if (!v) return null;

  // An older instance has one choice for both, and none for everyone.
  const everyone = v.everyone as Schemas["VoiceSettingsDto"]["everyone"] | undefined;
  const able = providers.data;
  const theirs = able?.find((p) => p.value === everyone?.provider_id)?.label ?? t("voiceMode.provider");
  return (
    <>
      <Title>{tv("listen.title")}</Title>
      <Ways
        ways={everyone ? ["instance", ...MODES] : MODES}
        hints={{ system: chat("voicePrivacy"), local: tv("localHint"), provider: tv("providerHint") }}
        chosen={v.as_instance ? "instance" : v.mode}
        provider={v.as_instance ? null : (v.provider_id ?? null)}
        providers={able}
        local={v.local_available}
        instance={everyone && tv(`listen.now.${everyone.mode}`, { provider: theirs })}
        busy={save.isPending}
        // A model belongs to what runs it.
        onChoose={(way, provider_id) =>
          save.mutate(
            way === "instance"
              ? { as_instance: true }
              : { as_instance: false, mode: way, provider_id, stt_model: null },
          )
        }
      />
      <Title>{tv("speak.title")}</Title>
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
      {everyone && (
        <Ways
          ways={MODES}
          hints={{
            system: tv("speak.hints.system"),
            local: tv("speak.hints.local"),
            provider: tv("speak.hints.provider"),
          }}
          chosen={v.speak_mode ?? v.mode}
          provider={v.speak_provider_id ?? null}
          providers={able}
          local={v.local_available}
          busy={save.isPending}
          // Models and voices belong to a way, and to a provider.
          onChoose={(way, id) =>
            way !== "instance" &&
            save.mutate({ speak_mode: way, speak_provider_id: id, tts_model: null, voice: null })
          }
        />
      )}
      {save.isError && <Notice tone="danger">{tc("error")}</Notice>}
    </>
  );
}

/** One choice among the phone, the instance and the providers, each with what it means. */
function Ways({
  ways,
  hints,
  chosen,
  provider,
  providers,
  local,
  instance,
  busy,
  onChoose,
}: {
  ways: readonly Way[];
  /** What each means for what it does here: writing down, or reading aloud. */
  hints: Record<Settings["mode"], string>;
  chosen: Way;
  provider: string | null;
  providers: { value: string; label: string }[] | undefined;
  /** Whether the instance has a voice service. */
  local: boolean;
  /** What "as decided for everyone" comes down to now. */
  instance?: string;
  busy: boolean;
  onChoose: (way: Way, provider: string | null) => void;
}) {
  const t = useTranslations("settings");
  const tv = useTranslations("shared.voice");
  const theme = useTheme();
  /** `provider`, until it is said which one. */
  const [asked, setAsked] = useState(false);
  const able = providers ?? [];
  const now = asked ? "provider" : chosen;
  const change = (to: Way, id: string | null) => {
    setAsked(false);
    onChoose(to, id);
  };
  const choose = (to: Way) => {
    if (to === chosen) return setAsked(false);
    if (to !== "provider") return change(to, null);
    if (able.length === 1) return change(to, able[0]!.value);
    setAsked(true);
  };
  const hint: Record<Way, string | undefined> = {
    instance,
    ...hints,
    provider: providers?.length === 0 ? tv("providerMissing") : hints.provider,
  };
  const name = (way: Way) => (way === "instance" ? tv("listen.instance") : t(`voiceMode.${way}`));
  return (
    <>
      <View accessibilityRole="radiogroup">
        {ways
          .filter((w) => w !== "local" || local)
          .map((w) => {
            const off = w === "provider" && able.length === 0 && chosen !== w;
            return (
              <Row
                key={w}
                onPress={off || busy ? undefined : () => choose(w)}
                accessibilityLabel={[name(w), hint[w]].filter(Boolean).join(". ")}
              >
                <View style={{ flex: 1, gap: 2, opacity: off ? 0.6 : 1 }}>
                  <Text style={{ color: theme.text, fontSize: 16 }}>{name(w)}</Text>
                  {hint[w] && <Note>{hint[w]}</Note>}
                </View>
                <Text accessibilityElementsHidden style={{ color: theme.accent, fontSize: 18 }}>
                  {now === w ? "●" : "○"}
                </Text>
              </Row>
            );
          })}
      </View>
      {now === "provider" && able.length > 1 && (
        <Pick
          label={tv("provider")}
          options={able}
          chosen={provider ? [provider] : []}
          onChange={([id]) => id && change("provider", id)}
        />
      )}
    </>
  );
}
