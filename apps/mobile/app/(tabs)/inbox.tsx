/** Actions waiting for an answer, and notifications (fetched from the instance, never from a push). */
import { RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { Button, Card, Label, Note, Title } from "@/ui/kit";
import { useTheme } from "@/ui/theme";

export default function Inbox() {
  const t = useTranslations("inbox");
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const approvals = useQuery({
    queryKey: ["inbox", "approvals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/approvals")),
  });
  const inbox = useQuery({
    queryKey: ["inbox", "list", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/notifications", { params: { query: { limit: 50 } } })),
  });
  const markAll = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/notifications/read", { body: {} })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["inbox"] }),
  });
  const pending = (approvals.data ?? []).filter((a) => a.status === "pending");
  const items = inbox.data?.items ?? [];
  const refreshing = approvals.isFetching || inbox.isFetching;

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      refreshControl={
        <RefreshControl
          refreshing={refreshing}
          onRefresh={() => void qc.invalidateQueries({ queryKey: ["inbox"] })}
        />
      }
    >
      {pending.length > 0 && (
        <View style={styles.section}>
          <Title>{t("approvals")}</Title>
          {pending.map((a) => (
            <ApprovalCard
              key={a.id}
              a={{
                id: a.id,
                title: a.title,
                summary: a.summary,
                risk: a.risk,
                canRemember: a.can_remember,
                status: a.status,
              }}
            />
          ))}
        </View>
      )}
      <View style={styles.section}>
        <Title>{t("notifications")}</Title>
        {items.length === 0 && !inbox.isLoading && <Note>{t("empty")}</Note>}
        {items.map((n) => (
          <Card key={n.id} style={n.read_at ? undefined : { borderColor: theme.accent }}>
            <Label>{n.title}</Label>
            {n.body ? <Note>{n.body}</Note> : null}
            <Note>{format.relativeTime(new Date(n.created_at))}</Note>
          </Card>
        ))}
        {(inbox.data?.unread ?? 0) > 0 && (
          <Button
            kind="plain"
            label={t("markAll")}
            busy={markAll.isPending}
            onPress={() => markAll.mutate()}
          />
        )}
      </View>
    </ScrollView>
  );
}

const styles = StyleSheet.create({ body: { padding: 16, gap: 20 }, section: { gap: 10 } });
