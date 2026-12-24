/** Everything that does not need a tab of its own. */
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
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
  const theme = useTheme();
  const router = useRouter();
  const items = [
    { icon: "memory", label: tm("title"), go: () => router.push("/memory") },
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
