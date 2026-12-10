/** Paired instances, notifications on this phone, voice, and the app's version. */
import { useState } from "react";
import { Alert, Switch, Text, View } from "react-native";
import Constants from "expo-constants";
import { Stack, useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { disablePush, enablePush, type PushState } from "@/native";
import { useApi, useApp } from "@/state";
import { Button, Card, Label, Note, Row, Screen, Title } from "@/ui/kit";
import { useTheme } from "@/ui/theme";

const MODES = ["system", "local", "provider"] as const;

export default function Settings() {
  const t = useTranslations("settings");
  const tc = useTranslations("common");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const app = useApp();
  const { instance, instances, session } = app;
  const qc = useQueryClient();
  const [push, setPush] = useState<PushState>();

  const channels = useQuery({
    queryKey: ["settings", instance?.id, "notifications"],
    queryFn: () => unwrap(api.GET("/api/v1/notifications/settings")),
  });
  const voice = useQuery({
    queryKey: ["settings", instance?.id, "voice"],
    queryFn: () => unwrap(api.GET("/api/v1/voice/settings")),
  });
  const saveVoice = useMutation({
    mutationFn: (change: { mode?: (typeof MODES)[number]; speak_replies?: boolean }) => {
      const { local_available: _, ...current } = voice.data!;
      return unwrap(api.PUT("/api/v1/voice/settings", { body: { ...current, ...change } }));
    },
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["settings", instance?.id, "voice"] }),
  });
  const togglePush = useMutation({
    mutationFn: async (on: boolean): Promise<PushState> => {
      if (!session) return "off";
      if (!on) {
        await disablePush(session);
        return "off";
      }
      return enablePush(session, Constants.deviceName ?? "Phone");
    },
    onSuccess: async (state) => {
      setPush(state);
      await app.setPush(state === "on");
    },
    onError: () => setPush("off"),
  });

  const forget = (id: string, url: string) =>
    Alert.alert(t("forget"), t("forgetBody", { host: new URL(url).host }), [
      { text: tc("cancel"), style: "cancel" },
      {
        text: t("forget"),
        style: "destructive",
        onPress: () =>
          void app.forget(id).then(() => {
            if (instances.length <= 1) router.replace("/connect");
          }),
      },
    ]);

  const mobilePush = channels.data?.available.mobile_push ?? false;
  const v = voice.data;

  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />

      <Title>{t("instances")}</Title>
      {instances.map((i) => (
        <Card key={i.id}>
          <Label>{i.name}</Label>
          <Note>{i.url}</Note>
          {i.id === instance?.id ? (
            <Note tone="ok">{t("inUse")}</Note>
          ) : (
            <Button kind="plain" label={t("use", { name: i.name })} onPress={() => void app.use(i.id)} />
          )}
          <Button kind="danger" label={t("forget")} onPress={() => forget(i.id, i.url)} />
        </Card>
      ))}
      <Button kind="plain" label={t("add")} onPress={() => router.push("/connect")} />

      <Title>{t("notifications")}</Title>
      {channels.data && !mobilePush ? (
        <Note>{t("pushUnavailable")}</Note>
      ) : (
        <>
          <Row>
            <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{t("notify")}</Text>
            <Switch
              accessibilityLabel={t("notify")}
              value={push ? push === "on" : !!instance?.push}
              disabled={!mobilePush || togglePush.isPending}
              onValueChange={(on) => togglePush.mutate(on)}
            />
          </Row>
          {push === "denied" && <Note tone="warn">{t("pushDenied")}</Note>}
          {push === "no_build" && <Note tone="warn">{t("pushNoBuild")}</Note>}
          <Note>{t("pushPrivacy")}</Note>
        </>
      )}

      {v && (
        <>
          <Title>{t("voice")}</Title>
          <View accessibilityRole="radiogroup">
            {MODES.filter((m) => m !== "local" || v.local_available).map((m) => (
              <Row
                key={m}
                onPress={() => saveVoice.mutate({ mode: m })}
                accessibilityLabel={t(`voiceMode.${m}`)}
              >
                <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{t(`voiceMode.${m}`)}</Text>
                <Text accessibilityElementsHidden style={{ color: theme.accent, fontSize: 18 }}>
                  {v.mode === m ? "●" : "○"}
                </Text>
              </Row>
            ))}
          </View>
          <Row>
            <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{t("speakReplies")}</Text>
            <Switch
              accessibilityLabel={t("speakReplies")}
              value={v.speak_replies}
              disabled={saveVoice.isPending}
              onValueChange={(on) => saveVoice.mutate({ speak_replies: on })}
            />
          </Row>
        </>
      )}

      <Note>{t("about", { version: Constants.expoConfig?.version ?? "" })}</Note>
    </Screen>
  );
}
