/** What this phone shows of Bragnan outside the app: its widgets, and the watch of an iPhone (ADR-0220). */
import { useEffect, useState } from "react";
import { Platform, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { connectWatch, glance } from "@/glance";
import { useGlanceOffered } from "@/glance/GlanceKeeper";
import { choose, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Button, Label, Note, Notice, Row, Screen, Title, Toggle } from "@/ui/kit";

export default function Outside() {
  const t = useTranslations("outside");
  const choices = useChoices();
  const offered = useGlanceOffered();

  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      <Note>{t("about")}</Note>
      {!glance && <Notice>{t("noBuild")}</Notice>}
      {glance && !offered && <Notice>{t("off")}</Notice>}
      {glance && offered && (
        <>
          <Title>{t("add")}</Title>
          <Note>{t(Platform.OS === "ios" ? "addIos" : "addAndroid")}</Note>
          <Row>
            <View style={{ flex: 1, gap: 2 }}>
              <Label>{t("names")}</Label>
              <Note>{t("namesHint")}</Note>
            </View>
            <Toggle
              label={t("names")}
              value={choices?.widgetTitles ?? false}
              disabled={!choices}
              onChange={(widgetTitles) => void choose({ widgetTitles })}
            />
          </Row>
          <Note>{t("privacy")}</Note>
          {Platform.OS === "ios" && <Watch />}
        </>
      )}
    </Screen>
  );
}

/** How often the phone asks whether the watch used its code, and how long it waits for it. */
const EVERY_MS = 2_000;
const PATIENCE_MS = 120_000;

function Watch() {
  const t = useTranslations("outside");
  const api = useApi();
  const { instance } = useApp();
  const failure = useFailure();
  const [late, setLate] = useState(false);
  const state = useQuery({ queryKey: ["watch"], queryFn: () => glance?.watch?.() ?? "none", staleTime: 0 });

  const connect = useMutation({
    mutationFn: async () => {
      setLate(false);
      const made = await unwrap(
        api.POST("/api/v1/me/pairings", { body: { kind: "mobile", label: "Apple Watch" } }),
      );
      // The address this phone uses and knows to answer, rather than the one the instance announces.
      const { code, fingerprint } = made;
      await connectWatch({ url: instance!.url, code, fingerprint, instance: instance!.id });
      return made.pairing.id;
    },
  });
  const id = connect.data;
  const used = useQuery({
    queryKey: ["watch", id],
    enabled: !!id && !late,
    queryFn: () => unwrap(api.GET("/api/v1/me/pairings/{id}", { params: { path: { id: id! } } })),
    refetchInterval: (q) => (q.state.data?.consumed_at ? false : EVERY_MS),
  });
  const done = !!used.data?.consumed_at;
  useEffect(() => {
    if (!id || done) return;
    const end = setTimeout(() => {
      setLate(true);
      // Nobody uses this code any more; it would end by itself a few minutes later.
      unwrap(api.DELETE("/api/v1/me/pairings/{id}", { params: { path: { id } } })).catch(() => undefined);
    }, PATIENCE_MS);
    return () => clearTimeout(end);
  }, [api, id, done]);
  const waiting = connect.isPending || (!!id && !done && !late);

  return (
    <>
      <Title>{`${t("watch")} · ${t("experimental")}`}</Title>
      <Note>{t("watchAbout")}</Note>
      {state.data === "none" && <Note>{t("watchNone")}</Note>}
      {state.data === "no_app" && <Notice>{t("watchNoApp")}</Notice>}
      {connect.error && <Notice tone="danger">{failure(connect.error)}</Notice>}
      {late && <Notice>{t("late")}</Notice>}
      {waiting && <Note strong>{t("connecting")}</Note>}
      {done && <Notice tone="ok">{t("connected")}</Notice>}
      {state.data === "ready" && !done && (
        <Button label={t("connect")} busy={waiting} onPress={() => connect.mutate()} />
      )}
      <Note>{t("devices")}</Note>
    </>
  );
}
