/** The reminders to come, in their subject of the inbox, each with the way to cancel it. */
import { Alert, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useRefused } from "./failure";
import { Card, IconButton, Label, Note } from "./kit";

export function ComingReminders() {
  const t = useTranslations("shared.inbox.reminders");
  const tc = useTranslations("common");
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["inbox", "reminders", instance?.id];
  const coming = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/reminders")) });
  const cancel = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/reminders/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
    onError: useRefused(),
  });
  if (!coming.data) return null;
  const sure = (r: { id: string; text: string }) =>
    Alert.alert(t("delete"), t("deleteConfirm", { text: r.text }), [
      { text: tc("back"), style: "cancel" },
      { text: t("delete"), style: "destructive", onPress: () => cancel.mutate(r.id) },
    ]);
  return (
    <Card>
      <Label>{t("coming")}</Label>
      {coming.data.length === 0 && <Note>{t("none")}</Note>}
      {coming.data.map((r) => (
        <View key={r.id} style={styles.line}>
          <View style={styles.said}>
            <Label>{r.text}</Label>
            <Note>
              {[
                r.next_at &&
                  format.dateTime(new Date(r.next_at), {
                    dateStyle: "medium",
                    timeStyle: "short",
                    timeZone: r.timezone,
                  }),
                r.repeat !== "never" && t(`repeats.${r.repeat}`),
              ]
                .filter(Boolean)
                .join(" · ")}
            </Note>
          </View>
          <IconButton
            icon="trash"
            label={t("deleteNamed", { text: r.text })}
            busy={cancel.isPending && cancel.variables === r.id}
            onPress={() => sure(r)}
          />
        </View>
      ))}
    </Card>
  );
}

const styles = StyleSheet.create({
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  said: { flex: 1, gap: 2 },
});
