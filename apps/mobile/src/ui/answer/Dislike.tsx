/** Says what is wrong with an answer, in a few touches, and asks for it again, as on the web (ADR-0237). */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { DISLIKES, DISLIKE_WORDS, dislikeMessage, type Dislike as Reason } from "@bragnan/client/dislike";
import { Text } from "@/ui/Text";
import { useFeature } from "../composer/message";
import { Icon } from "../icons";
import { Actions, Button, Field, Note } from "../kit";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import type { Ask } from "./context";

export function Dislike({
  question,
  over,
  ask,
  asking,
}: {
  question: string;
  /** Something else was asked after it: the message says which answer it is about. */
  over: boolean;
  ask: Ask;
  asking: boolean;
}) {
  const t = useTranslations("shared.dislike");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const checks = useFeature("self_check");
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState<ReadonlySet<Reason>>(new Set());
  const [words, setWords] = useState("");
  const close = () => {
    setOpen(false);
    setPicked(new Set());
    setWords("");
  };
  const press = (reason: Reason) => {
    const next = new Set(picked);
    if (!next.delete(reason)) next.add(reason);
    setPicked(next);
  };
  const send = (check: boolean) => {
    const first = question.trim().split("\n")[0]!.slice(0, 120);
    const message = dislikeMessage(picked, words, {
      reason: (d) => t(`said.${d}`),
      again: t("again"),
      about: over && first ? t("aboutAnswer", { question: first }) : undefined,
    });
    close();
    ask(message, check ? { check: true } : undefined);
  };
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t("label")}
        hitSlop={4}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [styles.open, { opacity: pressed ? 0.5 : 1 }]}
      >
        <Icon name="dislike" color={theme.muted} size={20} />
      </Pressable>
      <Sheet scrolls open={open} title={t("title")} close={tp("close")} onClose={close}>
        <Note>{t("intro")}</Note>
        <View style={styles.reasons}>
          {DISLIKES.map((d) => {
            const on = picked.has(d);
            return (
              <Pressable
                key={d}
                accessibilityRole="checkbox"
                accessibilityState={{ checked: on }}
                onPress={() => press(d)}
                style={[styles.reason, { borderColor: on ? theme.accent : theme.line }]}
              >
                {on && <Icon name="check" color={theme.accent} size={15} />}
                <Text style={[styles.words, { color: on ? theme.accent : theme.text }]}>
                  {t(`reason.${d}`)}
                </Text>
              </Pressable>
            );
          })}
        </View>
        <Field
          label={t("words")}
          placeholder={t("wordsHint")}
          value={words}
          onChangeText={setWords}
          maxLength={DISLIKE_WORDS}
          multiline
        />
        {checks && <Note>{t("redoCheckedAbout")}</Note>}
        <Actions end>
          <Button
            kind={checks ? "neutral" : "primary"}
            label={t("redo")}
            busy={asking}
            onPress={() => send(false)}
          />
          {checks && <Button label={t("redoChecked")} busy={asking} onPress={() => send(true)} />}
        </Actions>
      </Sheet>
    </>
  );
}

const styles = StyleSheet.create({
  open: { width: 44, height: 44, alignItems: "center", justifyContent: "center", marginStart: -12 },
  reasons: { flexDirection: "row", flexWrap: "wrap", gap: 8, paddingVertical: 6 },
  reason: {
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    borderWidth: 1,
    borderRadius: 22,
    paddingHorizontal: 15,
  },
  words: { fontSize: 14, fontWeight: "500" },
});
