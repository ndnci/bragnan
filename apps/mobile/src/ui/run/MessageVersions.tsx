/** The versions of a message that was asked again in other words (ADR-0199). */
import { I18nManager, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { Text } from "@/ui/Text";
import { Icon } from "../icons";
import { overSky, useTheme } from "../theme";

export interface Versions {
  /** The request of each version, the first one first. */
  all: readonly string[];
  /** One is on its way to the screen. */
  going: boolean;
  onGo: (id: string) => void;
}

/** Which version of a message is on screen, and the way to the others. Nothing when it has only one. */
export function MessageVersions({ id, all, going, onGo }: Versions & { id: string }) {
  const t = useTranslations("shared.message");
  const theme = useTheme();
  const at = all.indexOf(id);
  if (at < 0 || all.length < 2) return null;
  const step = (way: "previous" | "next") => {
    const to = all[at + (way === "next" ? 1 : -1)];
    return (
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t(way === "next" ? "nextVersion" : "previousVersion")}
        accessibilityState={{ disabled: !to || going }}
        disabled={!to || going}
        hitSlop={4}
        onPress={() => to && onGo(to)}
        style={[styles.step, { opacity: to ? 1 : 0.3 }, I18nManager.isRTL && { transform: [{ scaleX: -1 }] }]}
      >
        <Icon name={way} color={theme.muted} size={18} />
      </Pressable>
    );
  };
  return (
    <View style={[styles.versions, overSky(theme)]} accessibilityLabel={t("versions")}>
      {step("previous")}
      <Text accessibilityLiveRegion="polite" style={[styles.at, { color: theme.muted }]}>
        {t("version", { at: at + 1, count: all.length })}
      </Text>
      {step("next")}
    </View>
  );
}

const styles = StyleSheet.create({
  versions: { flexDirection: "row", alignItems: "center" },
  step: { width: 36, height: 30, alignItems: "center", justifyContent: "center" },
  at: { fontSize: 13, fontVariant: ["tabular-nums"] },
});
