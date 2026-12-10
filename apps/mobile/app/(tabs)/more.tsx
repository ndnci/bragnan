/** Everything that does not need a tab of its own. */
import { Text } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { Row, Screen } from "@/ui/kit";
import { useTheme } from "@/ui/theme";

export default function More() {
  const tm = useTranslations("memory");
  const ts = useTranslations("settings");
  const theme = useTheme();
  const router = useRouter();
  const items = [
    { label: tm("title"), go: () => router.push("/memory") },
    { label: ts("title"), go: () => router.push("/settings") },
  ];
  return (
    <Screen>
      {items.map((i) => (
        <Row key={i.label} onPress={i.go} accessibilityLabel={i.label}>
          <Text style={{ color: theme.text, fontSize: 17 }}>{i.label}</Text>
        </Row>
      ))}
    </Screen>
  );
}
