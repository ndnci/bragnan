/** This phone is not on the time of the account: which one Bragnan goes by, asked once (ADR-0227). */
import { StyleSheet, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { useTranslations } from "use-intl";
import { cityOf } from "@bragnan/client/timeZone";
import { useApp } from "@/state";
import { useAdoptZone, useZone } from "@/zone";
import { Button } from "./kit";
import { useTheme } from "./theme";
import { Text } from "./Text";

export function ZoneQuestion() {
  const t = useTranslations("shared.zone");
  const theme = useTheme();
  const { notice } = useApp();
  const zone = useZone();
  useAdoptZone(zone);
  const { device, account } = zone;
  // What the instance itself has to say comes first.
  if (zone.found !== "ask" || notice || !device || !account) return null;
  return (
    <SafeAreaView edges={["top"]} style={{ backgroundColor: theme.surface }}>
      <View style={[styles.box, { borderColor: theme.line }]} accessibilityLiveRegion="polite">
        <Text style={{ color: theme.text, fontSize: 15, lineHeight: 21 }}>
          {t("ask", { device: cityOf(device), account: cityOf(account) })}
        </Text>
        <View style={styles.row}>
          <Button
            small
            label={t("use", { place: cityOf(device) })}
            disabled={zone.saving}
            onPress={zone.follow}
          />
          <Button
            small
            kind="plain"
            label={t("keep", { place: cityOf(account) })}
            disabled={zone.saving}
            onPress={zone.keep}
          />
        </View>
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  box: { padding: 12, gap: 10, borderBottomWidth: StyleSheet.hairlineWidth },
  row: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
});
