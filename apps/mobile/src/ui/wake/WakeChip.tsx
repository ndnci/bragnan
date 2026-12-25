/** On the home screen: whether the microphone is open for the phrase, and one touch to stop or go on. */
import { Pressable, StyleSheet } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { listenAgain, setWake, useWake, useWakePhrase } from "@/wake";
import { Icon } from "../icons";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

export function WakeChip({
  short,
}: {
  /** Without the phrase, where other buttons need the room. */ short: boolean;
}) {
  const t = useTranslations("shared.wake");
  const theme = useTheme();
  const router = useRouter();
  const { state } = useWake();
  const phrase = useWakePhrase().data?.phrase?.phrase;
  if (state === "off" || !phrase) return null;
  const trouble = state === "trouble";
  const stopped = trouble || state === "paused";
  const color = trouble ? theme.danger : stopped ? theme.muted : theme.accent;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t(`state.${state}`, { phrase })}
      accessibilityHint={t(trouble ? "settings" : stopped ? "resume" : "pause")}
      hitSlop={5}
      onPress={() => {
        if (trouble) router.push("/settings");
        else if (stopped) listenAgain();
        else setWake({ paused: true });
      }}
      style={({ pressed }) => [
        styles.chip,
        { backgroundColor: theme.surface, borderColor: theme.line, opacity: pressed ? 0.8 : 1 },
      ]}
    >
      <Icon name={trouble ? "alert" : "mic"} size={15} color={color} />
      {!short && (
        <Text numberOfLines={1} style={[styles.phrase, { color }]}>
          {t("quoted", { phrase })}
        </Text>
      )}
      {!trouble && <Icon name={stopped ? "resume" : "pause"} size={14} color={theme.muted} />}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  chip: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    minHeight: 34,
    maxWidth: 220,
    borderWidth: 1,
    borderRadius: 17,
    paddingHorizontal: 11,
  },
  phrase: { flexShrink: 1, fontSize: 13.5 },
});
