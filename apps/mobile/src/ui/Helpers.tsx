/** The helpers of a request (ADR-0123): how many work, then what each does, with a stop for each. */
import { useState } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Button, Note, Notice } from "./kit";
import { Sheet } from "./Sheet";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

const LIVE = ["running", "queued", "paused", "waiting_user"];

export function Helpers({ runId, busy }: { runId: string; busy: boolean }) {
  const t = useTranslations("helpers");
  const tp = useTranslations("pick");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const [failed, setFailed] = useState(false);
  const queryKey = ["helpers", runId];
  const { data } = useQuery({
    queryKey,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/runs/{id}/helpers", { params: { path: { id: runId }, query: { limit: 100 } } }),
      ),
    refetchInterval: busy ? 3000 : false,
  });
  if (!data || data.totals.all === 0) return null;
  const { all, working } = data.totals;
  const stop = async (id: string) => {
    setFailed(false);
    try {
      await unwrap(api.POST("/api/v1/runs/{id}/cancel", { params: { path: { id } } }));
    } catch {
      setFailed(true);
    }
    await qc.invalidateQueries({ queryKey });
  };
  return (
    <>
      <Button
        kind="plain"
        label={working > 0 ? t("working", { count: all, working }) : t("count", { count: all })}
        onPress={() => setOpen(true)}
      />
      <Sheet open={open} title={t("title")} close={tp("close")} onClose={() => setOpen(false)}>
        {failed && <Notice tone="danger">{tc("error")}</Notice>}
        <ScrollView>
          {data.helpers.map((h) => (
            <View key={h.id} style={[styles.row, { borderColor: theme.line }]}>
              <View style={styles.said}>
                <Text style={[styles.name, { color: theme.text }]}>
                  {h.goal
                    ? t("named", { number: h.number, goal: h.goal })
                    : t("nameless", { number: h.number })}
                </Text>
                <Note>
                  {t(`state.${h.cancel_requested && LIVE.includes(h.status) ? "stopping" : h.status}`)}
                </Note>
              </View>
              {LIVE.includes(h.status) && !h.cancel_requested && (
                <Button
                  kind="plain"
                  label={t("stop")}
                  accessibilityLabel={t("stopOf", { number: h.number })}
                  onPress={() => void stop(h.id)}
                />
              )}
            </View>
          ))}
          {data.found > data.helpers.length && (
            <Note>{t("shown", { shown: data.helpers.length, total: data.found })}</Note>
          )}
        </ScrollView>
      </Sheet>
    </>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: "row", alignItems: "center", gap: 10, paddingVertical: 10, borderBottomWidth: 1 },
  said: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 20, fontWeight: "600" },
});
