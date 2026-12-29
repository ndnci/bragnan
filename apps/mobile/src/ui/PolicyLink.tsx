/** Opens the privacy policy of this build (app.config.ts): one that others publish has its own, or none. */
import { Linking } from "react-native";
import Constants from "expo-constants";
import { useTranslations } from "use-intl";
import { Button } from "@/ui/kit";

const POLICY = (Constants.expoConfig?.extra as { policy?: string } | undefined)?.policy;

export function PolicyLink() {
  const t = useTranslations("privacy");
  if (!POLICY) return null;
  return (
    <Button
      kind="plain"
      label={t("policy")}
      onPress={() => void Linking.openURL(POLICY).catch(() => undefined)}
    />
  );
}
