/** Private conversations (ADR-0118): starting one, and knowing that one is on. */
import type { Private } from "@bragnan/presence/states";
import { useState } from "react";
import { Alert, Pressable, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Note } from "./kit";
import { Sheet } from "./Sheet";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

export type { Private };
const WAYS: Private[] = ["with_memory", "blank"];

/** How long they stay after their last message, in words. */
function useTime(): string | null {
  const api = useApi();
  const { instance } = useApp();
  const format = useFormatter();
  const { data } = useQuery({
    queryKey: ["private", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/private-requests")),
  });
  if (!data) return null;
  const [value, unit] = data.hours > 24 ? [data.hours / 24, "day"] : [data.hours, "hour"];
  return format.number(value, { style: "unit", unit, unitDisplay: "long" });
}

/** The button that offers both ways to talk privately, each with what it means. */
export function PrivateStart({ onStart }: { onStart: (how: Private) => void }) {
  const t = useTranslations("private");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const time = useTime();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button small kind="plain" label={t("start")} onPress={() => setOpen(true)} />
      <Sheet open={open} title={t("start")} close={tp("close")} onClose={() => setOpen(false)}>
        {WAYS.map((how) => (
          <Pressable
            key={how}
            accessibilityRole="button"
            onPress={() => {
              setOpen(false);
              onStart(how);
            }}
            style={[styles.way, { borderColor: theme.line }]}
          >
            <Text style={[styles.name, { color: theme.text }]}>{t(`chip.${how}`)}</Text>
            <Note>{t(`about.${how}`)}</Note>
          </Pressable>
        ))}
        {time && <Note>{t("goes", { time })}</Note>}
        <Note>{t("limits")}</Note>
      </Sheet>
    </>
  );
}

/** Deletes a private conversation before its time, once the person is sure. */
export function useForgetPrivate(): (conversation: string, then?: () => void) => void {
  const t = useTranslations("private");
  const tc = useTranslations("common");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const remove = (id: string) =>
    unwrap(
      api.DELETE("/api/v1/private-requests/{conversation_id}", {
        params: { path: { conversation_id: id } },
      }),
    );
  return (id, then) =>
    Alert.alert(t("deleteNow"), t("deleteSure"), [
      { text: tc("cancel"), style: "cancel" },
      {
        text: t("deleteNow"),
        style: "destructive",
        onPress: () =>
          void remove(id).then(
            () => {
              void qc.invalidateQueries({ queryKey: ["board", instance?.id] });
              then?.();
            },
            () => Alert.alert(tc("error")),
          ),
      },
    ]);
}

/** What is written goes to a private conversation; the way out, and its end at once when it has begun. */
export function PrivateChip({
  how,
  conversation,
  onLeave,
}: {
  how: Private;
  conversation: string | null;
  onLeave: () => void;
}) {
  const t = useTranslations("private");
  const theme = useTheme();
  const forget = useForgetPrivate();
  return (
    <View style={styles.row}>
      <Text
        accessibilityHint={t(`about.${how}`)}
        style={[
          styles.chip,
          { color: theme.accent, borderColor: theme.accent, backgroundColor: theme.surface },
        ]}
      >
        {t(`chip.${how}`)}
      </Text>
      {conversation && (
        <Button small kind="danger" label={t("deleteNow")} onPress={() => forget(conversation, onLeave)} />
      )}
      <Button small kind="plain" label={t("leave")} onPress={onLeave} />
    </View>
  );
}

const styles = StyleSheet.create({
  way: { borderWidth: 1, borderRadius: 12, padding: 12, gap: 4 },
  name: { fontSize: 16, lineHeight: 22, fontWeight: "600" },
  row: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", justifyContent: "center", gap: 8 },
  chip: { fontSize: 13, borderWidth: 1, borderRadius: 12, paddingHorizontal: 10, paddingVertical: 3 },
});
