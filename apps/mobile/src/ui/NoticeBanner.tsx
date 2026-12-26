/** What the person must know about the instance in use: signed out, moved, or not proven. */
import { useRouter } from "expo-router";
import { StyleSheet, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { useTranslations } from "use-intl";
import { useApp } from "@/state";
import { Button, Notice } from "./kit";
import { useTheme } from "./theme";

export function NoticeBanner() {
  const t = useTranslations("settings");
  const tc = useTranslations("common");
  const theme = useTheme();
  const router = useRouter();
  const { notice, acceptMove, dismiss } = useApp();
  if (!notice) return null;
  return (
    <SafeAreaView edges={["top"]} style={{ backgroundColor: theme.surface }}>
      <View style={[styles.box, { borderColor: theme.line }]}>
        {notice.kind === "signedOut" && (
          <>
            <Notice tone="danger">{t("signedOut", { host: notice.host })}</Notice>
            <Button label={t("add")} onPress={() => router.push("/connect")} />
          </>
        )}
        {notice.kind === "moved" && (
          <>
            <Notice tone="warn">{t("moved", { host: notice.host, url: notice.url })}</Notice>
            <View style={styles.row}>
              <Button label={t("useAddress")} onPress={() => void acceptMove()} />
              <Button kind="plain" label={tc("cancel")} onPress={dismiss} />
            </View>
          </>
        )}
        {notice.kind === "untrusted" && (
          <Notice tone="danger">{t("untrusted", { host: notice.host })}</Notice>
        )}
      </View>
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  box: { padding: 12, gap: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  row: { flexDirection: "row", gap: 8 },
});
