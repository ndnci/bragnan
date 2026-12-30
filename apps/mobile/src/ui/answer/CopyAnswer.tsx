/** Copies an answer: its text with its headings, lists and tables, or a picture of what is on screen; or gives the picture. */
import { useEffect, useRef, useState } from "react";
import { AccessibilityInfo, Alert, Pressable, StyleSheet, View, type HostInstance } from "react-native";
import * as Clipboard from "expo-clipboard";
import { captureRef } from "react-native-view-shot";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { usePagesHere } from "@/pages";
import { useApi } from "@/state";
import { sharePicture } from "@/native";
import { MenuSheet } from "../AnswerMenu";
import { Icon } from "../icons";
import { PinOnPage } from "../pages/PinOnPage";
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
  const tg = useTranslations("shared.pages.pin");
  const theme = useTheme();
  const api = useApi();
  const [copied, setCopied] = useState<"text" | "picture" | null>(null);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);
  const pages = usePagesHere();
  const [pinning, setPinning] = useState(false);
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
  const drawn = async (result: "base64" | "tmpfile") => {
    const shown = sheet();
    if (!shown) throw new Error("nothing to take a picture of");
    return captureRef(shown, { format: "png", result });
  };
  const picture = () => run("picture", async () => Clipboard.setImageAsync(await drawn("base64")));
  // The window of the phone says what became of it.
  const give = () =>
    drawn("tmpfile")
      .then((uri) => sharePicture(uri.startsWith("file:") ? uri : `file://${uri}`))
      .catch(() => Alert.alert(t("save"), t("failed")));
  const press = { disabled: busy, hitSlop: 4 };
  return (
    <View style={styles.row}>
      <Pressable
        {...press}
        accessibilityRole="button"
        accessibilityLabel={t("text")}
        accessibilityState={{ disabled: busy, busy }}
        onPress={() => void words()}
        style={({ pressed }) => [styles.named, { opacity: busy || pressed ? 0.5 : 1 }]}
      >
        <Icon name={copied ? "check" : "copy"} color={copied ? theme.accent : theme.muted} size={20} />
        <Text numberOfLines={1} style={[styles.name, { color: theme.muted }]}>
          {t("copy")}
        </Text>
      </Pressable>
      <Pressable
        {...press}
        accessibilityRole="button"
        accessibilityLabel={t("more")}
        accessibilityState={{ disabled: busy, expanded: open }}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [styles.arrow, { opacity: busy || pressed ? 0.5 : 1 }]}
      >
        <Icon name="down" color={theme.muted} size={16} width={2} />
      </Pressable>
      <MenuSheet
        open={open}
        title={t("more")}
        groups={[
          {
            answers: [
              { value: "text", icon: "text", name: t("text") },
              { value: "picture", icon: "picture", name: t("picture") },
              { value: "save", icon: "download", name: t("save") },
              ...(pages ? [{ value: "pin" as const, icon: "pin" as const, name: tg("menu") }] : []),
            ],
          },
        ]}
        onClose={() => setOpen(false)}
        onPick={(what) => {
          if (what === "pin") setPinning(true);
          else void (what === "text" ? words() : what === "picture" ? picture() : give());
        }}
      />
      {pinning && <PinOnPage runId={id} text={text} onClose={() => setPinning(false)} />}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", flexShrink: 1 },
  named: {
    height: 38,
    flexDirection: "row",
    alignItems: "center",
    gap: 5,
    paddingHorizontal: 6,
    flexShrink: 1,
  },
  arrow: { width: 28, height: 38, alignItems: "center", justifyContent: "center" },
  name: { fontSize: 14, fontWeight: "500", flexShrink: 1 },
});
