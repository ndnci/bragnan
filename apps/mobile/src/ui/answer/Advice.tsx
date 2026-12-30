/** A better way to go on, which the person may not know of (ADR-0230): the web has its own (`views/Advice.tsx`). */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { thinkingOff } from "@bragnan/client/thinking";
import type { AdviceView, AdviceWay } from "@bragnan/client/views";
import { closeNote, useChoices } from "@/phone";
import { useFeature, useMay, useModels } from "../composer/message";
import { Icon, type IconName } from "../icons";
import { Button } from "../kit";
import { CompareModels } from "../run/CompareModels";
import { useTheme } from "../theme";
import { useAnswer } from "./context";
import { Line, Small } from "./parts";

const signs: Record<AdviceWay, IconName> = {
  think: "thinking",
  compare: "columns",
  research: "research",
  check: "checked",
  automate: "repeat",
  goal: "goal",
};

/** Whether `way` can be taken now: the model, the role or an administrator may have changed since it was written. */
function useOpen(way: AdviceWay): boolean {
  const { choice } = useModels(null);
  const compares = useFeature("compare_models");
  const researches = useMay("deep_research");
  const automates = useMay("automations");
  const checks = useFeature("self_check");
  const goals = useFeature("goals");
  if (way === "think") return thinkingOff(choice, null, "deep") === null;
  return {
    compare: compares,
    research: researches,
    check: checks,
    automate: automates,
    goal: goals && automates,
  }[way];
}

export function Advice({ way, why }: AdviceView) {
  const t = useTranslations("shared.advice");
  const tc = useTranslations("pick");
  const theme = useTheme();
  const { ask, asking, id, over, compared } = useAnswer();
  const open = useOpen(way);
  const kept = useChoices();
  const [comparing, setComparing] = useState(false);
  const note = `${id}-advice`;
  // Read only, or already followed by something else: there is nothing left to choose. Nor before the phone has
  // read what was closed: it would show, then go.
  if (over || !open || !kept || kept.closedNotes.includes(note) || (way === "compare" && !compared))
    return null;
  const go = () => {
    if (way === "compare") return setComparing(true);
    if (way === "think") return ask(t("think.message"), { thinking: "deep" });
    if (way === "research") return ask(t("research.message"), { research: true });
    if (way === "check") return ask(t("check.message"), { check: true });
    ask(t(way === "goal" ? "goal.message" : "automate.message"));
  };
  return (
    <View accessibilityLabel={t("title")} style={[styles.card, { borderColor: theme.line }]}>
      <Icon name={signs[way]} color={theme.accent} size={20} />
      <View style={styles.words}>
        <Line>{why}</Line>
        <View style={styles.row}>
          <Button small label={t(`${way}.action`)} busy={asking} onPress={go} />
        </View>
        <Small>{t(`${way}.about`)}</Small>
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={tc("close")}
        hitSlop={14}
        onPress={() => void closeNote(note)}
      >
        <Icon name="close" color={theme.muted} size={16} />
      </Pressable>
      {comparing && compared && (
        <CompareModels
          runId={id}
          onStarted={compared.onStarted}
          onGo={(to) => {
            setComparing(false);
            compared.onGo(to);
          }}
          onClose={() => setComparing(false)}
        />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  card: {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: 12,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 16,
    paddingHorizontal: 14,
    paddingVertical: 12,
  },
  words: { flex: 1, gap: 8 },
  row: { flexDirection: "row" },
});
