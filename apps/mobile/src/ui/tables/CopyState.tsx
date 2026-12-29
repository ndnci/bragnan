/**
 * Where a copy from a connected service is (ADR-0243), as on the web: its steps, how many rows, what it waits for, or why it is
 * stuck and what can be done.
 */
import { ActivityIndicator, Alert, Linking, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useFormatter, useTranslations } from "use-intl";
import {
  canBeLookedAt,
  canGoOn,
  isOfTheKey,
  percentOf,
  reasonOf,
  stepsOf,
  waitOf,
  type DataCopy,
  type StepState,
} from "@bragnan/client/copies";
import { useAskCopy, useCopyAct } from "@/copies";
import { useApp } from "@/state";
import { Bar } from "../Bar";
import { useRefused } from "../failure";
import { Icon, type IconName } from "../icons";
import { Button, Label, Note } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "@/ui/Text";

const LOOK = {
  running: { icon: "download", tone: "accent" },
  stuck: { icon: "alert", tone: "warn" },
  stopped: { icon: "stop", tone: "muted" },
  done: { icon: "check", tone: "ok" },
} as const satisfies Record<string, { icon: IconName; tone: string }>;
type Status = keyof typeof LOOK;
const isStatus = (s: string): s is Status => s in LOOK;

export function CopyState({ of, opens = false }: { of: DataCopy; opens?: boolean }) {
  const t = useTranslations("shared.copies");
  const tc = useTranslations("common");
  const theme = useTheme();
  const format = useFormatter();
  const router = useRouter();
  const refused = useRefused();
  const { session } = useApp();
  const act = useCopyAct();
  const ask = useAskCopy();
  const service = of.service;
  const status = isStatus(of.status) ? of.status : "stopped";
  const wait = waitOf(of);
  const percent = percentOf(of);
  const { icon, tone } = LOOK[wait ? "stuck" : status];
  const color = theme[tone];
  const table = of.table_id;
  const site = session?.instance.url.replace(/\/$/, "");
  const does = (what: "stop" | "resume" | "forget") =>
    act.mutate({ id: of.id, act: what }, { onError: refused });
  const onStop = () =>
    Alert.alert(t("running", { service }), t("stopConfirm", { service, copied: of.copied }), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("stop"), onPress: () => does("stop") },
    ]);
  const onAsk = () =>
    ask.mutate(
      { id: of.id, text: t("askRequest", { service, table: of.table_name ?? "" }) },
      {
        onSuccess: ({ run }) => router.push({ pathname: "/answer/[id]", params: { id: run.id } }),
        onError: refused,
      },
    );
  const left = [
    of.skipped > 0 && t("skipped", { count: of.skipped }),
    of.emptied > 0 && t("emptied", { count: of.emptied }),
  ].filter((x): x is string => !!x);
  return (
    <View
      style={[
        styles.box,
        { backgroundColor: mix(color, theme.surface, 0.1), borderColor: mix(color, theme.surface, 0.3) },
      ]}
    >
      <View style={styles.top}>
        <Icon name={icon} color={color} size={18} />
        <View style={styles.fill}>
          <Label>{t(status, { service })}</Label>
        </View>
      </View>
      {status !== "done" && <Steps of={of} />}
      {status !== "done" && percent !== null && (
        <Bar part={percent / 100} label={t(status, { service })} tone={color} />
      )}
      <Note strong>
        {of.copied === 0 && status === "running"
          ? t("starting")
          : of.total && status !== "done"
            ? t("progressOf", { copied: of.copied, total: Math.max(of.total, of.copied) })
            : t("progress", { copied: of.copied })}
      </Note>
      {wait && (
        <Note>
          {t(`waits.${wait.why}`, {
            service,
            time: format.dateTime(new Date(wait.until), {
              weekday: "long",
              hour: "2-digit",
              minute: "2-digit",
            }),
          })}
        </Note>
      )}
      {status === "running" && !wait && <Note>{t("background")}</Note>}
      {status === "stuck" && <Note>{t(`reasons.${reasonOf(of)}`, { service })}</Note>}
      {status === "stuck" && of.error_said && <Note>{t("said", { service, words: of.error_said })}</Note>}
      {(status === "stuck" || status === "stopped") && <Note>{t("safe", { copied: of.copied })}</Note>}
      {left.length > 0 && <Note>{left.join(" · ")}</Note>}
      <View style={styles.actions}>
        {status === "stuck" && isOfTheKey(of) && site && (
          <Button
            small
            label={t("openApis")}
            onPress={() => void Linking.openURL(`${site}/account/apis`).catch(() => undefined)}
          />
        )}
        {canBeLookedAt(of) && <Button small label={t("ask")} busy={ask.isPending} onPress={onAsk} />}
        {(canGoOn(of) || wait) && (
          <Button
            small
            kind="plain"
            label={t("resume")}
            busy={act.isPending}
            onPress={() => does("resume")}
          />
        )}
        {opens && table && of.copied > 0 && (
          <Button
            small
            kind="plain"
            label={t("open")}
            onPress={() => router.push({ pathname: "/table/[id]", params: { id: table } })}
          />
        )}
        {status === "running" && <Button small kind="plain" label={t("stop")} onPress={onStop} />}
        {(status === "done" || status === "stopped") && (
          <Button small kind="plain" label={t("forget")} onPress={() => does("forget")} />
        )}
      </View>
    </View>
  );
}

function Steps({ of }: { of: DataCopy }) {
  const t = useTranslations("shared.copies.steps");
  const theme = useTheme();
  const mark: Record<StepState, { icon: IconName; color: string }> = {
    done: { icon: "check", color: theme.ok },
    now: { icon: "point", color: theme.accent },
    wrong: { icon: "alert", color: theme.warn },
    waits: { icon: "point", color: theme.muted },
  };
  return (
    <View style={styles.steps}>
      {stepsOf(of).map(({ step, state }) => (
        <View
          key={step}
          accessible
          accessibilityLabel={`${t(step)}, ${t(`states.${state}`)}`}
          style={styles.step}
        >
          {state === "now" && !waitOf(of) ? (
            <ActivityIndicator size="small" color={theme.accent} />
          ) : (
            <Icon name={mark[state].icon} color={mark[state].color} size={14} />
          )}
          <Text style={[styles.word, { color: state === "waits" ? theme.muted : theme.text }]}>
            {t(step)}
          </Text>
        </View>
      ))}
    </View>
  );
}

const styles = StyleSheet.create({
  box: { borderWidth: 1, borderRadius: 14, padding: 12, gap: 10 },
  top: { flexDirection: "row", alignItems: "flex-start", gap: 10 },
  fill: { flex: 1 },
  steps: { flexDirection: "row", flexWrap: "wrap", columnGap: 14, rowGap: 6 },
  step: { flexDirection: "row", alignItems: "center", gap: 5 },
  word: { fontSize: 13, lineHeight: 18 },
  actions: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
});
