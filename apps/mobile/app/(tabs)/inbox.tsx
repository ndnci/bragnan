/**
 * Actions waiting for an answer, then the inbox one subject per line (ADR-0068): an automation or
 * a theme, with its unread count. Everything is fetched from the instance, never from a push.
 */
import { useCallback, useState } from "react";
import { RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useFocusEffect, useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { approvalBatches } from "@bragnan/client";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap } from "@bragnan/sdk";
import { useInboxCount } from "@/board";
import { useApi, useApp } from "@/state";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { ProposalCard } from "@/ui/Proposal";
import { HabitProposals } from "@/ui/HabitProposals";
import { hourLabel, subjectIcon, subjectName, subjectPreview } from "@/subjects";
import { Icon } from "@/ui/icons";
import { Button, Note, Row, Title } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";
import { useRefused } from "@/ui/failure";

export default function Inbox() {
  const t = useTranslations("inbox");
  const ts = useTranslations("shared.inbox");
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  // Asked from the computer, a question for this phone comes while the screen is already open (`useLive`).
  const approvals = useQuery({
    queryKey: ["inbox", "approvals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/approvals")),
    refetchInterval: LIVE_REREAD_MS,
  });
  // Settings people asked for, for who may decide (ADR-0140).
  const proposals = useQuery({
    queryKey: ["inbox", "proposals", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/proposals")),
  });
  const router = useRouter();
  const subjects = useQuery({
    queryKey: ["inbox", "subjects", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/subjects")),
  });
  const count = useInboxCount();
  const refused = useRefused();
  const markAll = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/notifications/read", { body: {} })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["inbox"] }),
    onError: refused,
  });
  // The oldest first, as they were asked.
  const pending = (approvals.data ?? [])
    .filter((a) => a.status === "pending")
    .reverse()
    .map((a) => ({
      id: a.id,
      tool: a.tool,
      title: a.title,
      summary: a.summary,
      shown: a.shown,
      risk: a.risk,
      canRemember: a.can_remember,
      service: a.service ?? null,
      automation: a.automation ?? null,
      question: a.question ?? null,
      reason: a.reason ?? null,
      reasonDetail: a.reason_detail ?? null,
      batchId: a.batch_id,
      status: a.status,
    }));
  const items = subjects.data ?? [];
  // The tab stays open behind the others: what waits for an answer is read again each time it is shown.
  const readAgain = useCallback(() => qc.invalidateQueries({ queryKey: ["inbox"] }), [qc]);
  useFocusEffect(
    useCallback(() => {
      void readAgain();
    }, [readAgain]),
  );
  const [pulled, setPulled] = useState(false);

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      refreshControl={
        <RefreshControl
          refreshing={pulled}
          onRefresh={() => {
            setPulled(true);
            void readAgain().finally(() => setPulled(false));
          }}
        />
      }
    >
      {(count.data?.unread ?? 0) > 0 && (
        <View style={styles.all}>
          <Button
            small
            kind="quiet"
            icon="checks"
            label={t("markAll")}
            busy={markAll.isPending}
            onPress={() => markAll.mutate()}
          />
        </View>
      )}
      {pending.length > 0 && (
        <View style={styles.section}>
          <Title>{t("approvals")}</Title>
          {approvalBatches(pending).map((asked) => (
            <ApprovalCard key={asked[0].id} asked={asked} />
          ))}
        </View>
      )}
      {(proposals.data?.length ?? 0) > 0 && (
        <View style={styles.section}>
          <Title>{t("proposals")}</Title>
          {proposals.data?.map((p) => (
            <ProposalCard key={p.id} proposal={p} />
          ))}
        </View>
      )}
      <HabitProposals />
      <View style={styles.section}>
        {items.length === 0 && !subjects.isLoading && <Note>{t("empty")}</Note>}
        {subjects.isLoading && <SkeletonRows />}
        <View>
          {items.map((s) => {
            const name = subjectName(s, ts);
            return (
              <Row
                key={s.id}
                accessibilityLabel={s.unread > 0 ? t("openUnread", { name, count: s.unread }) : name}
                onPress={() => router.push({ pathname: "/subject/[id]", params: { id: s.id } })}
              >
                <View style={[styles.mark, { backgroundColor: theme.surface }]}>
                  <Icon name={subjectIcon(s)} color={theme.accent} size={18} />
                </View>
                <View style={styles.grow}>
                  <View style={styles.name}>
                    <Text
                      numberOfLines={1}
                      style={[styles.title, { color: theme.text }, s.unread > 0 && styles.unread]}
                    >
                      {name}
                    </Text>
                    {s.delivery !== "immediate" && (
                      <View
                        accessible
                        accessibilityLabel={
                          s.delivery === "silent"
                            ? t("delivery.silent")
                            : t("delivery.digestAt", { hour: hourLabel(s.digest_hour) })
                        }
                      >
                        <Icon
                          name={s.delivery === "silent" ? "bellOff" : "clock"}
                          color={theme.muted}
                          size={14}
                        />
                      </View>
                    )}
                  </View>
                  {s.last_title ? (
                    <Text numberOfLines={1} style={[styles.preview, { color: theme.muted }]}>
                      {subjectPreview(s, name)}
                      {s.last_at ? ` · ${format.relativeTime(new Date(s.last_at), Date.now())}` : ""}
                    </Text>
                  ) : null}
                </View>
                {s.unread > 0 ? (
                  <Text style={[styles.badge, { backgroundColor: theme.accent, color: theme.accentText }]}>
                    {s.unread > 99 ? "99+" : s.unread}
                  </Text>
                ) : null}
              </Row>
            );
          })}
        </View>
      </View>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 20 },
  section: { gap: 10 },
  grow: { flex: 1, gap: 2 },
  // Over the space between the parts: alone on its line, at its end.
  all: { alignItems: "flex-end", marginVertical: -8 },
  mark: { width: 34, height: 34, borderRadius: 10, alignItems: "center", justifyContent: "center" },
  name: { flexDirection: "row", alignItems: "center", gap: 6 },
  title: { flexShrink: 1, fontSize: 16, lineHeight: 22 },
  unread: { fontWeight: "600" },
  preview: { fontSize: 13, lineHeight: 18 },
  badge: {
    minWidth: 24,
    paddingHorizontal: 6,
    borderRadius: 12,
    overflow: "hidden",
    textAlign: "center",
    fontSize: 13,
    fontWeight: "700",
    lineHeight: 22,
  },
});
