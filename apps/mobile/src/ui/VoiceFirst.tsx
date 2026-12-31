/** What the phone's own recognition does with what is said, read once before the first time somebody speaks. */
import { StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import type { Voice } from "@/voice";
import { Button } from "./kit";
import { Sheet } from "./Sheet";
import { Text } from "./Text";
import { useTheme } from "./theme";

/** How the person speaks and is read to, on every device of theirs. */
export function useVoiceChoices() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["voice", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/voice/settings")),
  });
}

export function VoiceFirst({ voice }: { voice: Voice }) {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const theme = useTheme();
  const api = useApi();
  const qc = useQueryClient();
  const { instance } = useApp();
  const settings = useVoiceChoices();
  /** They read what the phone's recognition does, or chose the instance's voice instead. */
  const listenWith = (by: "system" | "local") => {
    voice.toRead?.goOn(by);
    const s = settings.data;
    const kept =
      by === "system"
        ? unwrap(api.POST("/api/v1/voice/system-told"))
        : s &&
          unwrap(
            api.PUT("/api/v1/voice/settings", {
              body: {
                mode: "local",
                rate: s.rate,
                speak_replies: s.speak_replies,
                conversation: s.conversation,
              },
            }),
          );
    // Not kept (offline): it is said again the next time.
    void kept?.then(
      (now) => qc.setQueryData(["voice", instance?.id], now),
      () => undefined,
    );
  };
  return (
    <Sheet
      scrolls
      open={voice.toRead !== null}
      title={t("voiceFirst.title")}
      close={tc("cancel")}
      onClose={() => voice.toRead?.leave()}
    >
      <View style={styles.first}>
        <Text style={[styles.told, { color: theme.text }]}>{t("voicePrivacy")}</Text>
        <Button label={t("voiceFirst.goOn")} onPress={() => listenWith("system")} />
        {settings.data?.local_available && (
          <Button kind="plain" label={t("voiceFirst.instance")} onPress={() => listenWith("local")} />
        )}
      </View>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  first: { gap: 12 },
  told: { fontSize: 15.5, lineHeight: 22 },
});
