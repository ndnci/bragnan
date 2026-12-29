/**
 * Reports an offensive answer to who publishes the app, without leaving it, as both stores ask (ADR-0248). The assistant and the
 * instance hear nothing of it. All that is sent is shown first, and it works in the demo too.
 */
import { useState } from "react";
import { Platform, Pressable, ScrollView, StyleSheet, View } from "react-native";
import Constants from "expo-constants";
import { useLocale, useTranslations } from "use-intl";
import {
  ANSWER_LENGTH,
  COMMENT_LENGTH,
  REASONS,
  reportOf,
  sendReport,
  systemOf,
  type Outcome,
  type Reason,
  type Report,
} from "@/report/content";
import { REPORTS } from "@/report/where";
import { Text } from "@/ui/Text";
import { Icon } from "../icons";
import { Actions, Button, Field, Label, Note, Notice, Toggle } from "../kit";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";

/** The version people know, `16`: on Android the system gives the number of its interface first. */
const VERSION = Platform.OS === "android" ? Platform.constants.Release : String(Platform.Version);

export function ReportAnswer({ text }: { text: string }) {
  const t = useTranslations("report");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  if (!REPORTS) return null;
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t("label")}
        accessibilityHint={t("intro")}
        hitSlop={4}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [styles.open, { opacity: pressed ? 0.5 : 1 }]}
      >
        <Icon name="flag" color={theme.muted} size={20} />
      </Pressable>
      <Sheet open={open} title={t("label")} close={tp("close")} onClose={() => setOpen(false)}>
        {open && <Form to={REPORTS} text={text} />}
      </Sheet>
    </>
  );
}

function Form({ to, text }: { to: string; text: string }) {
  const t = useTranslations("report");
  const locale = useLocale();
  const theme = useTheme();
  const [reason, setReason] = useState<Reason | null>(null);
  const [comment, setComment] = useState("");
  const [whole, setWhole] = useState(false);
  /** What will be sent, once the person asked to see it. */
  const [shown, setShown] = useState<Report | null>(null);
  const [outcome, setOutcome] = useState<Outcome | "sending" | null>(null);
  const send = async (report: Report) => {
    setOutcome("sending");
    setOutcome(await sendReport(to, report));
  };

  if (outcome === "sent") return <Notice tone="ok">{t("sent")}</Notice>;
  if (shown)
    return (
      <>
        <ScrollView contentContainerStyle={styles.form}>
          <Label>{t("all")}</Label>
          <Said label={t("reason")}>{t(`reasons.${shown.reason}`)}</Said>
          {shown.comment && <Said label={t("comment")}>{shown.comment}</Said>}
          {shown.answer && <Said label={t("answer")}>{shown.answer}</Said>}
          <Said label={t("version")}>{shown.appVersion}</Said>
          <Said label={t("system")}>{shown.system}</Said>
          <Said label={t("language")}>{shown.language}</Said>
        </ScrollView>
        {(outcome === "many" || outcome === "failed") && <Notice tone="danger">{t(outcome)}</Notice>}
        <Actions end>
          <Button
            kind="neutral"
            label={t("change")}
            disabled={outcome === "sending"}
            onPress={() => {
              setOutcome(null);
              setShown(null);
            }}
          />
          <Button label={t("send")} busy={outcome === "sending"} onPress={() => void send(shown)} />
        </Actions>
      </>
    );
  return (
    <>
      <ScrollView contentContainerStyle={styles.form} keyboardShouldPersistTaps="handled">
        <Note>{t("intro")}</Note>
        <View accessibilityRole="radiogroup" accessibilityLabel={t("reason")} style={styles.reasons}>
          {REASONS.map((one) => {
            const on = reason === one;
            return (
              <Pressable
                key={one}
                accessibilityRole="radio"
                accessibilityState={{ checked: on }}
                onPress={() => setReason(one)}
                style={[styles.reason, { borderColor: on ? theme.accent : theme.line }]}
              >
                {on && <Icon name="check" color={theme.accent} size={15} />}
                <Text style={[styles.words, { color: on ? theme.accent : theme.text }]}>
                  {t(`reasons.${one}`)}
                </Text>
              </Pressable>
            );
          })}
        </View>
        <Field
          label={t("commentField")}
          placeholder={t("commentHint")}
          value={comment}
          onChangeText={setComment}
          maxLength={COMMENT_LENGTH}
          multiline
        />
        <View style={styles.whole}>
          <View style={styles.about}>
            <Label>{t("withAnswer")}</Label>
            <Note>{t(text.trim().length > ANSWER_LENGTH ? "withLongAnswer" : "withAnswerAbout")}</Note>
          </View>
          <Toggle label={t("withAnswer")} value={whole} onChange={setWhole} />
        </View>
      </ScrollView>
      <Actions end>
        <Button
          label={t("see")}
          disabled={!reason}
          onPress={() =>
            reason &&
            setShown(
              reportOf({
                reason,
                comment,
                answer: whole ? text : null,
                appVersion: Constants.expoConfig?.version ?? "0.0.0",
                system: systemOf(Platform.OS, VERSION),
                language: locale.slice(0, 2),
              }),
            )
          }
        />
      </Actions>
    </>
  );
}

function Said({ label, children }: { label: string; children: string }) {
  return (
    <View>
      <Note>{label}</Note>
      <Label>{children}</Label>
    </View>
  );
}

const styles = StyleSheet.create({
  open: { width: 44, height: 44, alignItems: "center", justifyContent: "center" },
  form: { gap: 10, paddingBottom: 4 },
  reasons: { flexDirection: "row", flexWrap: "wrap", gap: 8, paddingVertical: 6 },
  reason: {
    minHeight: 44,
    maxWidth: "100%",
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    borderWidth: 1,
    borderRadius: 22,
    paddingHorizontal: 15,
  },
  words: { flexShrink: 1, fontSize: 14, fontWeight: "500" },
  whole: { flexDirection: "row", alignItems: "center", gap: 12 },
  about: { flex: 1, gap: 2 },
});
