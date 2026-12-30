/** Paired instances, notifications on this phone, voice, and the app's version. */
import { useState } from "react";
import { Alert, Linking, View } from "react-native";
import Constants from "expo-constants";
import { Stack, useRouter } from "expo-router";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { FOLLOW, SUPPORT } from "@bragnan/client/support";
import { cityOf } from "@bragnan/client/timeZone";
import { unwrap } from "@bragnan/sdk";
import { disablePush, enablePush, type PushState } from "@/native";
import { glance } from "@/glance";
import { useGlanceOffered } from "@/glance/GlanceKeeper";
import { useFirstPage, useLayout } from "@/layout";
import { usePages, usePagesHere } from "@/pages";
import { choose, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { goGuide } from "@/ui/guideSteps";
import { useInMenus } from "@/ui/composer/message";
import { Computers } from "@/ui/Computers";
import { useLeaveDemo } from "@/ui/Demo";
import { useFailure } from "@/ui/failure";
import { Button, Card, Label, Note, Notice, Row, Screen, Title, Toggle } from "@/ui/kit";
import { Pick } from "@/ui/Pick";
import { PolicyLink } from "@/ui/PolicyLink";
import { AccentPicker } from "@/ui/AccentPicker";
import { LayoutPicture } from "@/ui/LayoutPicture";
import { useTheme } from "@/ui/theme";
import { VoiceSettings } from "@/ui/VoiceSettings";
import { WakeSettings } from "@/ui/wake/WakeSettings";
import { Text } from "@/ui/Text";
import { useZone } from "@/zone";

/** What opens when the person comes to Bragnan (ADR-0260). Without a page, there is nothing to choose. */
function FirstPage() {
  const t = useTranslations("shared.pages.first");
  const failure = useFailure();
  const offered = usePagesHere();
  const pages = usePages(offered).data ?? [];
  const { first, can, failed, choose } = useFirstPage();
  if (!can || !offered || pages.length === 0) return null;
  return (
    <>
      <Pick
        label={t("label")}
        options={[
          { value: "", label: t("home"), note: t("homeHint") },
          ...pages.map((page) => ({ value: page.id, label: page.name })),
        ]}
        chosen={[pages.some((page) => page.id === first) ? first : ""]}
        onChange={([id = ""]) => choose(id)}
      />
      <Note>{t("about")}</Note>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
    </>
  );
}

export default function Settings() {
  const t = useTranslations("settings");
  const tc = useTranslations("common");
  const tDemo = useTranslations("shared.demo");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const app = useApp();
  const choices = useChoices();
  const home = useLayout();
  const zone = useZone();
  const tz = useTranslations("shared.zone");
  const tl = useTranslations("shared.layout");
  const th = useTranslations("shared.health");
  const to = useTranslations("outside");
  const tp = useTranslations("privacy");
  const offered = useGlanceOffered();
  const computers = useInMenus("computers");
  const healthShown = useInMenus("health_data");
  const { instance, instances, session, demo } = app;
  const leaveDemo = useLeaveDemo();
  const [push, setPush] = useState<PushState>();

  const channels = useQuery({
    queryKey: ["settings", instance?.id, "notifications"],
    queryFn: () => unwrap(api.GET("/api/v1/notifications/settings")),
  });
  const health = useQuery({
    queryKey: ["health", instance?.id, "overview"],
    queryFn: () => unwrap(api.GET("/api/v1/health-data")),
    enabled: !demo,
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
        onPress: () => void app.forget(id),
      },
    ]);

  const mobilePush = channels.data?.available.mobile_push ?? false;

  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />

      {demo && (
        <Card>
          <Note>{tDemo("notice")}</Note>
          <Button label={tc("leaveDemo")} onPress={leaveDemo} />
        </Card>
      )}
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

      <Title>{t("display")}</Title>
      {home.can && (
        <Row>
          <LayoutPicture layout={home.layout} width={42} />
          <View style={{ flex: 1, gap: 2 }}>
            <Text style={{ color: theme.text, fontSize: 16 }}>{tl("label")}</Text>
            <Note>
              {home.layout.name ?? tl(home.layout.made ? "make.ofAdministrators" : `names.${home.layout.id}`)}
            </Note>
          </View>
          <Button small kind="plain" label={tl("change")} onPress={() => router.push("/layouts")} />
        </Row>
      )}
      <FirstPage />
      <AccentPicker />
      <Row>
        <View style={{ flex: 1 }}>
          <Text style={{ color: theme.text, fontSize: 16 }}>{t("tabNames")}</Text>
        </View>
        <Toggle
          label={t("tabNames")}
          value={choices?.tabNames ?? false}
          disabled={!choices}
          onChange={(tabNames) => void choose({ tabNames })}
        />
      </Row>
      {zone.account && (
        <>
          <Row>
            <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{tz("label")}</Text>
            <Text style={{ color: theme.muted, fontSize: 16 }}>{cityOf(zone.account)}</Text>
          </Row>
          {zone.device && <Note>{zone.same ? tz("same") : tz("here", { place: cityOf(zone.device) })}</Note>}
          {zone.device && !zone.same && (
            <Button kind="plain" label={tz("take")} busy={zone.saving} onPress={zone.follow} />
          )}
        </>
      )}
      <Button
        kind="plain"
        label={t("guideAgain")}
        onPress={() => {
          router.dismissTo("/chat");
          // Once the home screen is back in front.
          setTimeout(() => goGuide(0), 600);
        }}
      />

      <Title>{t("notifications")}</Title>
      {demo || (channels.data && !mobilePush) ? (
        <Note>{demo ? tDemo("refused") : t("pushUnavailable")}</Note>
      ) : (
        <>
          <Row>
            <Text style={{ flex: 1, color: theme.text, fontSize: 16 }}>{t("notify")}</Text>
            <Toggle
              label={t("notify")}
              value={push ? push === "on" : !!instance?.push}
              disabled={!mobilePush || togglePush.isPending}
              onChange={(on) => togglePush.mutate(on)}
            />
          </Row>
          {push === "denied" && <Notice tone="warn">{t("pushDenied")}</Notice>}
          {push === "no_build" && <Notice tone="warn">{t("pushNoBuild")}</Notice>}
          <Note>{t("pushPrivacy")}</Note>
        </>
      )}

      <VoiceSettings />
      <WakeSettings />

      {!demo && health.data?.on && healthShown && (
        <>
          <Title>{th("title")}</Title>
          <Note>{t("health")}</Note>
          <Button kind="plain" label={t("healthOpen")} onPress={() => router.push("/health")} />
        </>
      )}

      {!demo && glance && offered && (
        <>
          <Title>{to("title")}</Title>
          <Note>{to("about")}</Note>
          <Button kind="plain" label={to("open")} onPress={() => router.push("/outside")} />
        </>
      )}

      {!demo && computers && <Computers />}

      <Title>{tp("title")}</Title>
      <Note>{tp("intro")}</Note>
      <Note>{tp("others")}</Note>
      <PolicyLink />

      <Title>{t("support.title")}</Title>
      <Note>{t("support.about")}</Note>
      <Button
        kind="plain"
        label={t("support.discord")}
        onPress={() => void Linking.openURL(SUPPORT.discord).catch(() => undefined)}
      />
      <Button
        kind="plain"
        label={t("support.issues")}
        onPress={() => void Linking.openURL(SUPPORT.issues).catch(() => undefined)}
      />
      {FOLLOW.map(({ id, name, url }) => (
        <Button
          key={id}
          kind="plain"
          label={name}
          onPress={() => void Linking.openURL(url).catch(() => undefined)}
        />
      ))}

      <Note>{t("about", { version: Constants.expoConfig?.version ?? "" })}</Note>
    </Screen>
  );
}
