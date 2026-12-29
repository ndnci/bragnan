/**
 * What this app sends, and to whom, with the way to its privacy policy. Health Connect opens it too, when somebody asks why
 * Bragnan wants to read health data (modules/glance): it needs no instance.
 */
import { Stack } from "expo-router";
import { useTranslations } from "use-intl";
import { REPORTS } from "@/report/where";
import { Note, Screen, Title } from "@/ui/kit";
import { PolicyLink } from "@/ui/PolicyLink";

export default function Privacy() {
  const t = useTranslations("privacy");
  const th = useTranslations("health");
  const ts = useTranslations("shared.health");
  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      <Note>{t("intro")}</Note>
      <Note>{t("others")}</Note>
      {REPORTS && <Note>{t("reports")}</Note>}
      <Title>{ts("title")}</Title>
      <Note>{th("intro")}</Note>
      <Note>{th("privacy")}</Note>
      <Note>{th("readers")}</Note>
      <PolicyLink />
    </Screen>
  );
}
