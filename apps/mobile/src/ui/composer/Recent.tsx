/** The person's recent requests, from the message box: one opened again shows its answer, and goes on. */
import { useEffect, useState } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import { useRecentRequests, type Opened } from "@/board";
import { Field, Note, Notice } from "../kit";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

export function Recent({
  open,
  onClose,
  onOpen,
}: {
  open: boolean;
  onClose: () => void;
  onOpen: (request: Opened) => void;
}) {
  const t = useTranslations("shared.composer.recent");
  const tp = useTranslations("pick");
  const format = useFormatter();
  const theme = useTheme();
  const [words, setWords] = useState("");
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const soon = setTimeout(() => setAsked(words.trim()), 250);
    return () => clearTimeout(soon);
  }, [words]);
  const recent = useRecentRequests(asked, open);
  const list = recent.data ?? [];
  return (
    <Sheet open={open} title={t("title")} close={tp("close")} onClose={onClose}>
      <Field
        label={t("search")}
        value={words}
        maxLength={200}
        onChangeText={setWords}
        returnKeyType="search"
      />
      {recent.isError ? (
        <Notice tone="danger">{t("error")}</Notice>
      ) : recent.isPending ? (
        <ActivityIndicator color={theme.accent} />
      ) : (
        list.length === 0 && <Note>{t(asked ? "noMatch" : "empty")}</Note>
      )}
      <ScrollView keyboardShouldPersistTaps="handled" style={styles.list}>
        {list.map((r) => (
          <Pressable
            key={r.run_id}
            accessibilityRole="button"
            onPress={() => {
              onClose();
              setWords("");
              onOpen({ ...r, title: r.context_title ?? r.question });
            }}
            style={({ pressed }) => [styles.request, { borderColor: theme.line, opacity: pressed ? 0.7 : 1 }]}
          >
            <Text numberOfLines={2} style={[styles.question, { color: theme.text }]}>
              {r.question}
            </Text>
            <Note>
              {[
                format.relativeTime(new Date(r.created_at), new Date()),
                r.context_title && t("topic", { title: r.context_title }),
              ]
                .filter(Boolean)
                .join(" · ")}
            </Note>
          </Pressable>
        ))}
      </ScrollView>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  list: { flexGrow: 0, flexShrink: 1 },
  request: { minHeight: 52, gap: 2, paddingVertical: 9, borderBottomWidth: StyleSheet.hairlineWidth },
  question: { fontSize: 15.5, lineHeight: 21 },
});
