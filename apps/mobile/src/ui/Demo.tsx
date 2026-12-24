/** What the demo adds to the screens (ADR-0129): what to ask it, and the way out, on every one of them. */
import { StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { useApp } from "@/state";
import { Button } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

/** The room the way out takes above the sphere at rest. */
export const LEAVE_HEIGHT = 40;

/** Back to the person's own instance, or to the screen that pairs this phone. */
export function useLeaveDemo() {
  const { leaveDemo, instances } = useApp();
  const router = useRouter();
  return () => {
    if (router.canDismiss()) router.dismissAll();
    router.replace(instances.length > 0 ? "/chat" : "/connect");
    leaveDemo();
  };
}

export function LeaveDemo() {
  const t = useTranslations("common");
  const leave = useLeaveDemo();
  return <Button small kind="plain" label={t("leaveDemo")} onPress={leave} />;
}

export function DemoRequests({ requests, onAsk }: { requests: string[]; onAsk: (text: string) => void }) {
  const t = useTranslations("shared.demo");
  const theme = useTheme();
  return (
    <View style={styles.requests}>
      <Text accessibilityRole="header" style={[styles.title, { color: theme.muted }]}>
        {t("tryAsking")}
      </Text>
      {requests.map((r) => (
        <Button key={r} small kind="plain" label={r} onPress={() => onAsk(r)} />
      ))}
      <Text style={[styles.notice, { color: theme.muted }]}>{t("notice")}</Text>
    </View>
  );
}

const styles = StyleSheet.create({
  requests: { alignItems: "center", gap: 8 },
  notice: { fontSize: 13, lineHeight: 18, textAlign: "center" },
  title: { fontSize: 14, lineHeight: 20, fontWeight: "600" },
});
