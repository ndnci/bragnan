/** Everything this Bragnan can do (ADR-0238): hidden from one's own menus, or asked for, as in My Bragnan on the web. */
import { useState } from "react";
import { Linking, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { fold } from "@bragnan/client/table";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { usePreferences } from "@/layout";
import { useApi, useApp } from "@/state";
import { useMay } from "@/ui/composer/message";
import { useFailure } from "@/ui/failure";
import { Badge, Button, Card, Field, Label, Note, Notice, Screen, Title } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";

type Feature = Schemas["OfferedFeature"];

/** The server keeps no more. */
const MOST = 500;

export default function Features() {
  const t = useTranslations("shared.features");
  const api = useApi();
  const failure = useFailure();
  const { instance } = useApp();
  const [typed, setTyped] = useState("");
  const all = useQuery({
    queryKey: ["features", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/features")),
  });
  const looked = fold(typed).split(/\s+/).filter(Boolean);
  const shown = (all.data ?? []).filter((f) => {
    // An instance newer than this app may have others.
    if (!t.has(`names.${f.id}.name`)) return false;
    const text = fold(`${t(`names.${f.id}.name`)} ${t(`names.${f.id}.about`)}`);
    return looked.every((word) => text.includes(word));
  });
  const groups = [...new Set(shown.map((f) => f.group))];
  return (
    <Screen>
      <Stack.Screen options={{ title: t("tab") }} />
      <Note>{t("intro")}</Note>
      <Field label={t("search")} value={typed} onChangeText={setTyped} autoCorrect={false} />
      {all.isLoading && <SkeletonRows />}
      {all.isError && <Notice tone="danger">{failure(all.error)}</Notice>}
      {all.data && shown.length === 0 && <Note>{t("none")}</Note>}
      {groups.map((group) => (
        <View key={group} style={{ gap: 10 }}>
          {t.has(`groups.${group}`) && <Title>{t(`groups.${group}`)}</Title>}
          {shown
            .filter((f) => f.group === group)
            .map((f) => (
              <One key={f.id} feature={f} />
            ))}
        </View>
      ))}
    </Screen>
  );
}

function One({ feature: f }: { feature: Feature }) {
  const t = useTranslations("shared.features");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const failure = useFailure();
  const { instance } = useApp();
  const { said, save } = usePreferences();
  // They turn it on themselves, in Administration, which is on the web.
  const decides = useMay("features");
  const hidden = said?.hidden_features ?? [];
  const [asking, setAsking] = useState(false);
  const [note, setNote] = useState("");
  const name = t(`names.${f.id}.name`);
  const gone = hidden.includes(f.id);
  const ask = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/v1/features/{id}/ask", {
          params: { path: { id: f.id } },
          body: { note: note.trim() },
        }),
      ),
    onSuccess: (now) => {
      setAsking(false);
      setNote("");
      qc.setQueryData(["features", instance?.id], now);
    },
  });
  const hides = f.on && f.menus;
  const turnsOn = decides && !f.on;
  const asks = !decides && f.askable && !f.asked_at;
  const state = f.asked_at ? (f.on ? "askedOff" : "asked") : f.on ? (gone ? "hidden" : "on") : "off";
  return (
    <Card>
      <View style={{ flexDirection: "row", justifyContent: "space-between", gap: 10 }}>
        <View style={{ flex: 1 }}>
          <Label>{name}</Label>
        </View>
        <Badge tone={state === "on" ? "ok" : state.startsWith("asked") ? "warn" : "muted"}>{t(state)}</Badge>
      </View>
      <Note>{t(`names.${f.id}.about`)}</Note>
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      {asking ? (
        <>
          <Note>{t(f.on ? "askOffInfo" : "askInfo")}</Note>
          <Field
            label={t(f.on ? "whyOff" : "why")}
            placeholder={t("whyHelp")}
            value={note}
            onChangeText={setNote}
            maxLength={MOST}
            multiline
          />
          {ask.isError && <Notice tone="danger">{failure(ask.error)}</Notice>}
          <Button small label={t("send")} busy={ask.isPending} onPress={() => ask.mutate()} />
          <Button small kind="plain" label={tc("cancel")} onPress={() => setAsking(false)} />
        </>
      ) : hides || turnsOn || asks ? (
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
          {hides && (
            <Button
              small
              kind="plain"
              label={t(gone ? "show" : "hide")}
              accessibilityLabel={`${t(gone ? "show" : "hide")}: ${name}`}
              onPress={() =>
                save.mutate({
                  hidden_features: gone ? hidden.filter((id) => id !== f.id) : [...hidden, f.id],
                })
              }
            />
          )}
          {turnsOn && (
            <Button
              small
              kind="plain"
              label={t("turnOn")}
              accessibilityLabel={`${t("turnOn")}: ${name}`}
              accessibilityHint={t("turnOnInfo")}
              onPress={() =>
                void Linking.openURL(`${instance?.url.replace(/\/$/, "")}/admin/features`).catch(
                  () => undefined,
                )
              }
            />
          )}
          {asks && (
            <Button
              small
              kind="plain"
              label={t(f.on ? "askOff" : "ask")}
              accessibilityLabel={`${t(f.on ? "askOff" : "ask")}: ${name}`}
              onPress={() => setAsking(true)}
            />
          )}
        </View>
      ) : null}
    </Card>
  );
}
