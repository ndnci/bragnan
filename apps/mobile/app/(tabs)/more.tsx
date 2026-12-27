/** Everything that does not need a tab of its own. */
import { useRouter } from "expo-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Icon } from "@/ui/icons";
import { Row, Screen } from "@/ui/kit";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function More() {
  const tm = useTranslations("memory");
  const ts = useTranslations("settings");
  const ti = useTranslations("shared.imports");
  const tw = useTranslations("shared.waysOut");
  const tb = useTranslations("shared.backups");
  const tn = useTranslations("shared.interpreter");
  const tt = useTranslations("shared.tables");
  const theme = useTheme();
  const router = useRouter();
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const items = [
    // An older instance has none, and an administrator can turn them off.
    ...(me.data?.features?.includes("tables")
      ? [{ icon: "table" as const, label: tt("title"), go: () => router.push("/tables") }]
      : []),
    { icon: "memory", label: tm("title"), go: () => router.push("/memory") },
    ...(me.data?.features?.includes("interpreter")
      ? [{ icon: "language" as const, label: tn("title"), go: () => router.push("/interpreter") }]
      : []),
    { icon: "download", label: ti("title"), go: () => router.push("/import") },
    { icon: "wayOut", label: tw("title"), go: () => router.push("/ways-out") },
    { icon: "history", label: tb("title"), go: () => router.push("/backups") },
    { icon: "settings", label: ts("title"), go: () => router.push("/settings") },
  ] as const;
  return (
    <Screen>
      {items.map((i) => (
        <Row key={i.label} onPress={i.go} accessibilityLabel={i.label}>
          <Icon name={i.icon} color={theme.accent} />
          <Text style={{ color: theme.text, fontSize: 17 }}>{i.label}</Text>
        </Row>
      ))}
    </Screen>
  );
}
