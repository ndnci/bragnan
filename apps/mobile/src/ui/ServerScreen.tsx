/**
 * A connected service has a screen for this result (ADR-0165). It is the service's own page, which only a browser
 * keeps apart from the rest: it opens in the web app, with its answer.
 */
import { useQuery } from "@tanstack/react-query";
import { Linking, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Card, Note } from "./kit";

export function ServerScreen({ id, runId }: { id: string; runId: string }) {
  const t = useTranslations("shared.screen");
  const api = useApi();
  const { instance } = useApp();
  const { data } = useQuery({
    queryKey: ["mcp", "screens", id],
    queryFn: () => unwrap(api.GET("/api/v1/mcp/screens/{id}", { params: { path: { id } } })),
    staleTime: Infinity,
  });
  const site = instance?.url.replace(/\/$/, "");
  // Gone with the service it came from: the answer has its text.
  if (!data || !site) return null;
  return (
    <Card>
      <Note>{t("elsewhere", { server: data.server })}</Note>
      <View style={styles.row}>
        <Button
          small
          label={t("openElsewhere")}
          onPress={() => void Linking.openURL(`${site}/requests/${runId}/answer`).catch(() => undefined)}
        />
      </View>
    </Card>
  );
}

const styles = StyleSheet.create({ row: { flexDirection: "row" } });
