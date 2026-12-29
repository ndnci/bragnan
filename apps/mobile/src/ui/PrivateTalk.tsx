/** Private conversations (ADR-0118): how long they stay, and knowing that one is on. The arrow of the button that sends starts one. */
import type { Private } from "@bragnan/presence/states";
import { Alert, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

export type { Private };
export const WAYS: Private[] = ["with_memory", "blank"];

/** How long they stay after their last message, in words. */
export function usePrivateTime(): string | null {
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
  row: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", justifyContent: "center", gap: 8 },
  chip: { fontSize: 13, borderWidth: 1, borderRadius: 12, paddingHorizontal: 10, paddingVertical: 3 },
});
