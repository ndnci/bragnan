/** Copies an answer: its text with its headings, lists and tables, or a picture of what is on screen. */
import { useEffect, useRef, useState } from "react";
import { AccessibilityInfo, Alert, Pressable, StyleSheet, View, type HostInstance } from "react-native";
import * as Clipboard from "expo-clipboard";
import { captureRef } from "react-native-view-shot";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Icon } from "../icons";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

/** `text`: the answer as it was written; `sheet`: what its picture shows, once pressed. */
export function CopyAnswer({
  id,
  text,
  sheet,
}: {
  id: string;
  text: string;
  sheet: () => HostInstance | null | undefined;
}) {
  const t = useTranslations("shared.reading");
  const theme = useTheme();
  const api = useApi();
  const [copied, setCopied] = useState<"text" | "picture" | null>(null);
  const [busy, setBusy] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const run = async (what: "text" | "picture", work: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    try {
      await work();
      setCopied(what);
      AccessibilityInfo.announceForAccessibility(t("copied"));
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(null), 2500);
    } catch {
      // In a window: beside the buttons there is no room for a sentence.
      Alert.alert(t(what), t("failed"));
    } finally {
      setBusy(false);
    }
  };
  const words = () =>
    run("text", async () => {
      const html = await unwrap(api.GET("/api/v1/runs/{id}/answer", { params: { path: { id } } })).then(
        (answer) => answer.html,
        () => null,
      );
      // The phone keeps the plain text beside the form, for where it cannot go. Without the instance, the
      // answer is still on screen: its words are copied as they were written.
      if (html) await Clipboard.setStringAsync(html, { inputFormat: Clipboard.StringFormat.HTML });
      else await Clipboard.setStringAsync(text);
    });
  const picture = () =>
    run("picture", async () => {
      const shown = sheet();
      if (!shown) throw new Error("nothing to take a picture of");
      await Clipboard.setImageAsync(await captureRef(shown, { format: "png", result: "base64" }));
    });

  const button = (what: "text" | "picture", onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t(what)}
      accessibilityState={{ disabled: busy, busy }}
      disabled={busy}
      hitSlop={4}
      onPress={onPress}
      style={({ pressed }) => [
        styles.round,
        what === "text" && styles.named,
        { opacity: busy || pressed ? 0.5 : 1 },
      ]}
    >
      <Icon
        name={copied === what ? "check" : what === "text" ? "copy" : "picture"}
        color={copied === what ? theme.accent : theme.muted}
        size={20}
      />
      {what === "text" && (
        <Text numberOfLines={1} style={[styles.name, { color: theme.muted }]}>
          {t("copy")}
        </Text>
      )}
    </Pressable>
  );
  return (
    <View style={styles.row}>
      {button("text", () => void words())}
      {button("picture", () => void picture())}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", flexShrink: 1 },
  round: { width: 38, height: 38, alignItems: "center", justifyContent: "center" },
  named: { width: "auto", flexDirection: "row", gap: 5, paddingHorizontal: 6, flexShrink: 1 },
  name: { fontSize: 14, fontWeight: "500", flexShrink: 1 },
});
