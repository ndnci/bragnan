/** Health data (ADR-0217): whether this phone sends it to the person's own instance, what goes, and what is there. */
import { useState } from "react";
import { Alert, Linking, Platform, View } from "react-native";
import { Stack } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { figure, MEASURES, workoutOf, type Measure } from "@bragnan/client/health";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { phoneHealth } from "@/health/phone";
import { sendHealth } from "@/health/send";
import { choose, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Actions, Button, Card, Label, Note, Notice, Row, Screen, Title, Toggle } from "@/ui/kit";
import { PolicyLink } from "@/ui/PolicyLink";
import { SkeletonRows } from "@/ui/Skeleton";

type Day = Schemas["HealthDay"];

const STORE = "market://details?id=com.google.android.apps.healthdata";
/** Days shown here; the web app draws a month. */
const SHOWN = 3;

export default function Health() {
  const t = useTranslations("health");
  const ts = useTranslations("shared.health");
  const tc = useTranslations("common");
  const format = useFormatter();
  const api = useApi();
  const qc = useQueryClient();
  const failure = useFailure();
  const choices = useChoices();
  const { instance, demo } = useApp();
  const id = instance?.id ?? "";
  const on = !!choices?.health.includes(id);
  const [refused, setRefused] = useState(false);

  const there = useQuery({
    queryKey: ["health", id, "overview"],
    queryFn: () => unwrap(api.GET("/api/v1/health-data")),
  });
  const last = useQuery({
    queryKey: ["health", id, "days"],
    queryFn: () => unwrap(api.GET("/api/v1/health-data/days")),
  });
  const state = useQuery({
    queryKey: ["phone-health"],
    queryFn: async () => (phoneHealth ? phoneHealth.state() : ("build" as const)),
  });
  const again = () => qc.invalidateQueries({ queryKey: ["health", id] });
  const send = useMutation({
    mutationFn: async () => (choices ? sendHealth(api, id, choices) : 0),
    onSuccess: again,
  });
  const turn = useMutation({
    mutationFn: async (wanted: boolean) => {
      if (!choices || !phoneHealth) return;
      const others = choices.health.filter((i) => i !== id);
      if (!wanted) return choose({ health: others });
      const allowed = await phoneHealth.ask();
      setRefused(!allowed);
      if (!allowed) return;
      await choose({ health: [...others, id] });
      send.mutate();
    },
  });
  const remove = useMutation({
    mutationFn: async () => {
      // First on this phone, or it would send the last days again.
      if (choices)
        await choose({
          health: choices.health.filter((i) => i !== id),
          healthSent: Object.fromEntries(Object.entries(choices.healthSent).filter(([i]) => i !== id)),
        });
      await unwrap(api.DELETE("/api/v1/health-data"));
    },
    onSettled: again,
  });
  const askRemove = () =>
    Alert.alert(ts("sureTitle"), t("deleteBody"), [
      { text: tc("cancel"), style: "cancel" },
      { text: ts("sureDo"), style: "destructive", onPress: () => remove.mutate() },
    ]);

  const said = (d: Day, what: Measure) => {
    const v = figure(d, what);
    if (v === null) return null;
    if (what === "steps") return format.number(v);
    if (what === "sleep")
      return ts("hours", { hours: Math.floor(v / 60), minutes: String(v % 60).padStart(2, "0") });
    if (what === "heart") return ts("beats", { count: v });
    return format.number(v, { style: "unit", unit: "kilogram", maximumFractionDigits: 1 });
  };
  const wrong = turn.error ?? send.error ?? remove.error;
  const sent = choices?.healthSent[id];
  const can = state.data === "ready" && there.data?.on && !demo;

  return (
    <Screen>
      <Stack.Screen options={{ title: ts("title") }} />
      <Note>{t("intro")}</Note>
      {there.error && (
        <>
          <Notice tone="danger">{failure(there.error)}</Notice>
          <Button kind="plain" label={tc("retry")} onPress={() => void there.refetch()} />
        </>
      )}
      {there.data && !there.data.on && <Notice>{ts("off")}</Notice>}
      {state.data === "build" && <Notice>{t("noBuild")}</Notice>}
      {state.data === "missing" && <Notice>{t("missing")}</Notice>}
      {state.data === "update" && (
        <>
          <Notice>{t("update")}</Notice>
          <Button
            kind="plain"
            label={t("getIt")}
            onPress={() => void Linking.openURL(STORE).catch(() => undefined)}
          />
        </>
      )}

      <Row>
        <View style={{ flex: 1, gap: 2 }}>
          <Label>{t("send")}</Label>
          <Note>{t("sendHint", { host: instance ? new URL(instance.url).host : "" })}</Note>
        </View>
        <Toggle
          label={t("send")}
          value={on}
          disabled={!choices || turn.isPending || (!on && !can)}
          onChange={(wanted) => turn.mutate(wanted)}
        />
      </Row>
      {refused && <Notice>{t("refused")}</Notice>}
      {wrong && <Notice tone="danger">{failure(wrong)}</Notice>}
      {on && (
        <Card>
          {sent && (
            <Note tone="ok">{t("sent", { time: format.relativeTime(new Date(sent), new Date()) })}</Note>
          )}
          {/* An iPhone never tells an app that it was refused: it only looks as if there were nothing. */}
          {send.isSuccess && send.data === 0 && (
            <Notice>{t(Platform.OS === "ios" ? "nothingIos" : "nothing")}</Notice>
          )}
          <Actions>
            <Button small kind="light" label={t("now")} busy={send.isPending} onPress={() => send.mutate()} />
            <Button small kind="neutral" label={t("choose")} onPress={() => phoneHealth?.settings()} />
          </Actions>
        </Card>
      )}

      <Title>{t("privacyTitle")}</Title>
      <Note>{t("privacy")}</Note>
      <Note>{t("readers")}</Note>
      <PolicyLink />

      <Title>{t("there")}</Title>
      {last.isLoading && <SkeletonRows />}
      {last.error && <Notice tone="danger">{failure(last.error)}</Notice>}
      {last.data?.length === 0 && <Note>{t("none")}</Note>}
      {last.data?.slice(0, SHOWN).map((d) => (
        <Card key={d.day}>
          <Label>
            {format.dateTime(new Date(`${d.day}T12:00:00Z`), { dateStyle: "full", timeZone: "UTC" })}
          </Label>
          {MEASURES.map((m) => {
            const value = said(d, m);
            return value === null ? null : <Note key={m}>{`${ts(`measures.${m}`)} · ${value}`}</Note>;
          })}
          {(d.workouts ?? []).map((w, i) => (
            <Note
              key={i}
            >{`${ts(`workouts.${workoutOf(w.kind)}`)} · ${ts("minutes", { count: w.minutes })}`}</Note>
          ))}
        </Card>
      ))}
      {!!last.data?.length && (
        <Actions end>
          <Button
            small
            kind="danger"
            icon="trash"
            label={ts("delete")}
            busy={remove.isPending}
            onPress={askRemove}
          />
        </Actions>
      )}
    </Screen>
  );
}
