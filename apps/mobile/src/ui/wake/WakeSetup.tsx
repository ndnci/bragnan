/**
 * Choosing the phrase that wakes Bragnan by saying it, as on the web: three times to learn it, three times in a
 * row to prove it, then something else for a while. It cannot be skipped.
 */
import { useEffect, useRef, useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { requestRecordingPermissionsAsync } from "expo-audio";
import { useTranslations } from "use-intl";
import {
  advance,
  LEARN_TIMES,
  OTHER_MS,
  PHRASE_LETTERS,
  phraseProblem,
  START,
  TRY_TIMES,
  USUAL_PHRASE,
  type Heard,
  type News,
  type Order,
  type Sensitivity,
  type Setup,
} from "@bragnan/wake";
import { useApp } from "@/state";
import { setWake, useSaveWakePhrase, type WakeTrouble } from "@/wake";
import { Icon } from "../icons";
import { Button, Field, Note, Notice } from "../kit";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";
import { Ear } from "./Ear";

export function WakeSetup({
  current,
  onKept,
  onClose,
}: {
  current: { phrase: string; sensitivity: Sensitivity } | null;
  /** It is kept: this phone listens for it. */
  onKept: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.wake");
  const tw = useTranslations("wake");
  const tc = useTranslations("common");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const { instance } = useApp();
  const save = useSaveWakePhrase();
  const [phrase, setPhrase] = useState(current?.phrase ?? USUAL_PHRASE);
  const [asked, setAsked] = useState(false);
  /** The microphone and the engine are wanted; each time is a new one. */
  const [opening, setOpening] = useState(0);
  const [model, setModel] = useState<string | null>(null);
  const [setup, setSetup] = useState<Setup | null>(null);
  const [talking, setTalking] = useState(false);
  const [trouble, setTrouble] = useState<WakeTrouble | null>(null);
  const [left, setLeft] = useState(1);
  const problem = phraseProblem(phrase);
  const sensitivity = current?.sensitivity ?? "normal";
  const step = setup?.step;

  // This sheet has the microphone while it is open.
  useEffect(() => {
    setWake({ choosing: true });
    return () => setWake({ choosing: false });
  }, []);

  const stop = () => {
    setOpening(0);
    setSetup(null);
    setTalking(false);
  };
  const failed = (why: WakeTrouble) => {
    stop();
    setTrouble(why);
  };
  const start = async () => {
    setAsked(true);
    if (problem) return;
    setTrouble(null);
    if (!(await requestRecordingPermissionsAsync()).granted) return failed("denied");
    setOpening((n) => n + 1);
  };
  const heard = (what: Heard) => setSetup((s) => s && advance(s, what));
  const onNews = (news: News) => {
    if (news.kind === "ready") {
      setModel(news.model);
      setSetup(START);
    } else if (news.kind === "talking") setTalking(news.now);
    else if (news.kind === "failed") failed(news.old ? "old" : "failed");
    else heard(news);
  };

  // Something else is said for a while.
  const round = setup?.note === "silent";
  useEffect(() => {
    if (step !== "other") return;
    const began = Date.now();
    const timer = setInterval(() => {
      const rest = 1 - (Date.now() - began) / OTHER_MS;
      setLeft(Math.max(0, rest));
      if (rest > 0) return;
      clearInterval(timer);
      setSetup((s) => s && advance(s, { kind: "over" }));
    }, 200);
    return () => clearInterval(timer);
  }, [step, round]);

  const said = phrase.trim();
  const keep = () => {
    if (!setup || !model) return;
    save.mutate({ phrase: said, sounds: setup.lines, model, sensitivity }, { onSuccess: onKept });
  };
  const kept = useRef(false);
  useEffect(() => {
    if (step !== "done" || kept.current) return;
    kept.current = true;
    keep();
  });

  const times = step === "learn" ? LEARN_TIMES : TRY_TIMES;
  const order: Exclude<Order, { kind: "open" }> =
    !setup || step === "done"
      ? { kind: "rest" }
      : step === "learn"
        ? { kind: "learn" }
        : { kind: "try", lines: setup.lines, sensitivity };

  return (
    <Sheet open title={t("setup.title")} close={tp("close")} onClose={onClose}>
      {instance && opening > 0 && step !== "done" && (
        <Ear key={opening} url={instance.url} hearing order={order} onNews={onNews} onLost={failed} />
      )}
      <ScrollView contentContainerStyle={styles.body} keyboardShouldPersistTaps="handled">
        {!setup && (
          <>
            <Field
              label={t("setup.phrase")}
              value={phrase}
              maxLength={PHRASE_LETTERS.max}
              editable={opening === 0}
              onChangeText={setPhrase}
            />
            {asked && problem ? (
              <Notice tone="danger">{t(`setup.problem.${problem}`)}</Notice>
            ) : (
              <Note>{t("setup.phraseHint")}</Note>
            )}
            <Note>{t("setup.plan")}</Note>
            <Note>{t("onDevice")}</Note>
            {trouble && <Notice tone="danger">{tw(trouble)}</Notice>}
            <Button label={t("setup.start")} busy={opening > 0} onPress={() => void start()} />
          </>
        )}
        {setup && setup.step !== "done" && (
          <>
            <Text style={[styles.step, { color: theme.text }]}>{t(`setup.steps.${setup.step}`)}</Text>
            {step === "other" ? (
              <>
                <Text style={[styles.other, { color: theme.text, borderColor: theme.line }]}>
                  {t("setup.other")}
                </Text>
                <View
                  accessible
                  accessibilityRole="progressbar"
                  accessibilityLabel={t("setup.steps.other")}
                  accessibilityValue={{ min: 0, max: 100, now: Math.round((1 - left) * 100) }}
                  style={[styles.track, { backgroundColor: theme.line }]}
                >
                  <View
                    style={[
                      styles.done,
                      { backgroundColor: theme.accent, width: `${Math.round((1 - left) * 100)}%` },
                    ]}
                  />
                </View>
              </>
            ) : (
              <>
                <Text style={[styles.phrase, { color: theme.text }]}>{t("quoted", { phrase: said })}</Text>
                <View
                  accessible
                  accessibilityRole="image"
                  accessibilityLabel={t("setup.count", { count: setup.count, times })}
                  style={styles.marks}
                >
                  {Array.from({ length: times }, (_, i) => {
                    const on = i < setup.count;
                    return (
                      <View
                        key={i}
                        style={[
                          styles.mark,
                          {
                            borderColor: on ? theme.accent : theme.line,
                            backgroundColor: on ? theme.accent : "transparent",
                          },
                        ]}
                      >
                        {on && <Icon name="check" size={16} color={theme.accentText} />}
                      </View>
                    );
                  })}
                </View>
              </>
            )}
            <Text accessibilityLiveRegion="polite" style={[styles.now, { color: theme.muted }]}>
              {t(talking ? "setup.hearing" : "setup.waiting")}
            </Text>
            {setup.note && <Notice>{t(`setup.note.${setup.note}`)}</Notice>}
            <Button kind="plain" label={t("setup.change")} onPress={stop} />
          </>
        )}
        {step === "done" && (
          <>
            {save.isError ? (
              <Notice tone="danger">{tc("error")}</Notice>
            ) : (
              save.isSuccess && <Notice tone="ok">{t("setup.done", { phrase: said })}</Notice>
            )}
            <Button
              label={save.isError ? tc("retry") : tp("close")}
              busy={save.isPending}
              onPress={save.isError ? keep : onClose}
            />
          </>
        )}
      </ScrollView>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  body: { gap: 12, paddingBottom: 8 },
  step: { fontSize: 15.5, lineHeight: 22 },
  other: { fontSize: 16, lineHeight: 25, borderStartWidth: 2, paddingStart: 12 },
  track: { height: 5, borderRadius: 3, overflow: "hidden" },
  done: { height: 5, borderRadius: 3 },
  phrase: { fontSize: 24, lineHeight: 32, fontWeight: "600", textAlign: "center" },
  marks: { flexDirection: "row", justifyContent: "center", gap: 9 },
  mark: {
    width: 30,
    height: 30,
    borderRadius: 15,
    borderWidth: 1,
    alignItems: "center",
    justifyContent: "center",
  },
  now: { fontSize: 13, textAlign: "center" },
});
