/** Where one is among the questions of a topic, with the way to the one before and the next: a swipe does the same. */
import { ActivityIndicator, I18nManager, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { Icon } from "./icons";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

export function PageArrows({
  at,
  count,
  earlier,
  reading,
  onGo,
}: {
  at: number;
  count: number;
  /** There are others before the first one here. */
  earlier: boolean;
  reading: boolean;
  onGo: (way: "previous" | "next") => void;
}) {
  const t = useTranslations("shared.reading");
  const theme = useTheme();
  const arrow = (way: "previous" | "next", off: boolean, label: string) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: off }}
      disabled={off}
      hitSlop={8}
      onPress={() => onGo(way)}
      style={({ pressed }) => [
        styles.arrow,
        { backgroundColor: theme.surface, borderColor: theme.line, opacity: off ? 0.4 : pressed ? 0.7 : 1 },
        I18nManager.isRTL && styles.turned,
      ]}
    >
      <Icon name={way} size={18} color={theme.text} />
    </Pressable>
  );
  const first = at === 0 && !earlier;
  const last = at === count - 1;
  return (
    <View style={styles.row}>
      {arrow("previous", first || reading, t(first ? "noPrevious" : "previous"))}
      {reading ? (
        <ActivityIndicator size="small" color={theme.muted} />
      ) : (
        // How many there are before the first one here is not known.
        !earlier && (
          <Text accessibilityLiveRegion="polite" style={[styles.at, { color: theme.muted }]}>
            {t("position", { at: at + 1, count })}
          </Text>
        )
      )}
      {arrow("next", last, t(last ? "noNext" : "next"))}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 14, paddingBottom: 10 },
  arrow: {
    width: 34,
    height: 34,
    borderWidth: 1,
    borderRadius: 17,
    alignItems: "center",
    justifyContent: "center",
  },
  turned: { transform: [{ scaleX: -1 }] },
  at: { fontSize: 13.5, minWidth: 48, textAlign: "center" },
});
