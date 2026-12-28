/**
 * Their words say that it cannot wait, and other requests of theirs work: it can go first, if they want (ADR-0230).
 * Under their message, while it is not over.
 */
import { useState } from "react";
import { Alert, Pressable, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { closeNote, useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Button, Card, Note } from "../kit";
import { useTheme } from "../theme";

export function FirstNote({ runId }: { runId: string }) {
  const t = useTranslations("shared.advice.urgent");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const failure = useFailure();
  const kept = useChoices();
  const [busy, setBusy] = useState(false);
  const note = `${runId}-urgent`;
  const params = { params: { path: { id: runId } } };
  const key = ["request", instance?.id, runId, "urgent"];
  const { data: run } = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", params)),
  });
  if (run?.advice !== "urgent" || run.urgent || !kept || kept.closedNotes.includes(note)) return null;
  const first = async () => {
    setBusy(true);
    try {
      await unwrap(api.PUT("/api/v1/runs/{id}/urgent", { ...params, body: { urgent: true } }));
      await qc.invalidateQueries({ queryKey: key });
    } catch (e) {
      Alert.alert(t("action"), failure(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card style={styles.card}>
      <View style={styles.said}>
        <Icon name="urgent" color={theme.accent} size={18} />
        <View style={styles.words}>
          <Note>{t("said")}</Note>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={tp("close")}
          hitSlop={14}
          onPress={() => void closeNote(note)}
        >
          <Icon name="close" color={theme.muted} size={16} />
        </Pressable>
      </View>
      <Button small kind="plain" label={t("action")} busy={busy} onPress={() => void first()} />
      <Note>{t("about")}</Note>
    </Card>
  );
}

const styles = StyleSheet.create({
  // A card of its own: on the sky alone, the planets pass behind its words.
  card: { alignItems: "flex-start" },
  said: { flexDirection: "row", alignItems: "flex-start", gap: 10, alignSelf: "stretch" },
  words: { flex: 1 },
});
