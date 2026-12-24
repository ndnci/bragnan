/** Copies an answer: its text with its headings, lists and tables, or a picture of what is on screen. */
import { useEffect, useRef, useState } from "react";
import { Pressable, StyleSheet, Text, View, type HostInstance } from "react-native";
import * as Clipboard from "expo-clipboard";
import { captureRef } from "react-native-view-shot";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Icon } from "../icons";
import { useTheme } from "../theme";

/** `sheet`: what its picture shows, once pressed. */
export function CopyAnswer({ id, sheet }: { id: string; sheet: () => HostInstance | null | undefined }) {
  const t = useTranslations("shared.reading");
  const theme = useTheme();
  const api = useApi();
  const [told, setTold] = useState<"copied" | "failed" | null>(null);
  const [busy, setBusy] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const run = async (work: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    try {
      await work();
      setTold("copied");
    } catch {
      setTold("failed");
    } finally {
      setBusy(false);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setTold(null), 4000);
    }
  };
  const text = () =>
    run(async () => {
      const answer = await unwrap(api.GET("/api/v1/runs/{id}/answer", { params: { path: { id } } }));
      // The phone keeps the plain text beside it, for where a form cannot go.
      await Clipboard.setStringAsync(answer.html, { inputFormat: Clipboard.StringFormat.HTML });
    });
  const picture = () =>
    run(async () => {
      const shown = sheet();
      if (!shown) throw new Error("nothing to take a picture of");
      await Clipboard.setImageAsync(await captureRef(shown, { format: "png", result: "base64" }));
    });

  const button = (icon: "copy" | "picture", label: string, onPress: () => void) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: busy, busy }}
      disabled={busy}
      hitSlop={4}
      onPress={onPress}
      style={({ pressed }) => [styles.round, { opacity: busy || pressed ? 0.5 : 1 }]}
    >
      <Icon name={icon} color={theme.muted} size={20} />
    </Pressable>
  );
  return (
    <View style={styles.row}>
      {told && (
        <Text
          accessibilityLiveRegion="polite"
          style={[styles.told, { color: told === "copied" ? theme.muted : theme.warn }]}
        >
          {t(told)}
        </Text>
      )}
      {button("copy", t("text"), () => void text())}
      {button("picture", t("picture"), () => void picture())}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", flexShrink: 1 },
  round: { width: 38, height: 38, alignItems: "center", justifyContent: "center" },
  told: { flexShrink: 1, fontSize: 13 },
});
