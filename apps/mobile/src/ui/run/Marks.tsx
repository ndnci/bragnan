/** What a request works with, above its question: what the person chose for it, and the deep research Bragnan turned on. */
import { Alert, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { RunView } from "@bragnan/client/run";
import { marksOf, type Mark } from "@bragnan/client/requestLimits";
import { useGiven, type Hurrying } from "@/hurrying";
import { Text } from "@/ui/Text";
import { Icon, type IconName } from "../icons";
import { Button, Card, Note } from "../kit";
import { overSky, useTheme } from "../theme";

const ICONS: Record<Mark, IconName> = {
  urgent: "urgent",
  goal: "goal",
  fast: "fast",
  research: "research",
  researchByAgent: "research",
  check: "checked",
  deep: "thinking",
  quick: "spark",
};

export function Marks({ id, view }: { id: string; view: RunView | null }) {
  const t = useTranslations("shared.marks");
  const tc = useTranslations("shared.composer");
  const tl = useTranslations("shared.limits.chip");
  const tk = useTranslations("shared.thinking");
  const tu = useTranslations("shared.urgent");
  const tv = useTranslations("shared.selfCheck");
  const tg = useTranslations("shared.asGoal");
  const tf = useTranslations("shared.fast");
  const theme = useTheme();
  const run = useGiven(id, view);
  const marks = run ? marksOf(run) : [];
  if (!run || marks.length === 0) return null;
  const why = run.research_reason;
  const words: Record<Mark, [name: string, about: string]> = {
    urgent: [tu("title"), tu("hint.all")],
    goal: [tg("title"), tg("hint")],
    fast: [tf("title"), tf("about")],
    research: [tl("research"), tc("researchHint")],
    researchByAgent: [t("byBragnan"), why ? t("reason", { reason: why }) : tc("researchHint")],
    check: [tv("title"), tv("hint")],
    deep: [tk("deep.chip"), tk("deep.about")],
    quick: [tk("quick.chip"), tk("quick.about")],
  };
  return (
    <View style={styles.marks} accessibilityLabel={t("label")}>
      {marks.map((mark) => {
        const [name, about] = words[mark];
        return (
          <Pressable
            key={mark}
            accessibilityRole="button"
            accessibilityLabel={`${name}. ${about}`}
            hitSlop={6}
            // What a pointer reads by resting on it.
            onPress={() => Alert.alert(name, about)}
            style={({ pressed }) => [styles.mark, overSky(theme), { opacity: pressed ? 0.6 : 1 }]}
          >
            <Icon name={ICONS[mark]} size={13} color={theme.accent} />
            <Text style={[styles.name, { color: theme.muted }]}>{name}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

/** It has worked for long: an answer now, with what it found, in fast mode (ADR-0286). */
export function LateNote({ hurrying, minutes }: { hurrying: Hurrying; minutes: number }) {
  const t = useTranslations("shared.fast.late");
  return (
    <Card style={styles.late}>
      <Note>{t("said", { minutes })}</Note>
      <Button small label={t("do")} busy={hurrying.busy} onPress={() => hurrying.set(true)} />
    </Card>
  );
}

const styles = StyleSheet.create({
  marks: {
    flexDirection: "row",
    flexWrap: "wrap",
    justifyContent: "flex-end",
    alignSelf: "flex-end",
    gap: 5,
    marginBottom: 5,
  },
  mark: {
    flexDirection: "row",
    alignItems: "center",
    gap: 4,
    paddingVertical: 3,
    paddingHorizontal: 9,
    borderRadius: 999,
  },
  name: { fontSize: 12, lineHeight: 16 },
  // A card of its own: on the sky alone, the planets pass behind its words.
  late: { alignItems: "flex-start" },
});
