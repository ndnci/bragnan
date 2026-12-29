/**
 * One subject of the inbox (ADR-0068): its messages, read or not, and how they reach this person
 * (at once, one daily digest, or silently). A push for this subject opens this screen.
 */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap, type components } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { hourLabel, subjectName } from "@/subjects";
import { Button, Card, Label, Note, Screen } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";
import { useRefused } from "@/ui/failure";

type Delivery = components["schemas"]["SubjectDelivery"];
const DELIVERIES: Delivery[] = ["immediate", "digest", "silent"];

export default function SubjectScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("inbox");
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const subject = useQuery({
    queryKey: ["inbox", "subject", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/subjects/{id}", { params: { path: { id } } })),
    enabled: !!id,
  });
  const messages = useQuery({
    queryKey: ["inbox", "subject", instance?.id, id, "messages"],
    queryFn: () =>
      unwrap(api.GET("/api/v1/notifications", { params: { query: { subject: id, limit: 100 } } })),
    enabled: !!id,
  });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["inbox"] });
  const refused = useRefused();
  const setDelivery = useMutation({
    mutationFn: (body: { delivery: Delivery; digest_hour?: number }) =>
      unwrap(api.PATCH("/api/v1/subjects/{id}", { params: { path: { id } }, body })),
    onSuccess: refresh,
    onError: refused,
  });
  const markAll = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/subjects/{id}/read", { params: { path: { id } } })),
    onSuccess: refresh,
    onError: refused,
  });
  const markOne = useMutation({
    mutationFn: (n: string) => unwrap(api.POST("/api/v1/notifications/read", { body: { ids: [n] } })),
    onSuccess: refresh,
    onError: refused,
  });

  const remind = useMutation({
    mutationFn: ({ n, on }: { n: string; on: boolean }) =>
      unwrap(api.POST("/api/v1/notifications/{id}/reminders", { params: { path: { id: n } }, body: { on } })),
    onSuccess: (_, { n, on }) => {
      setStopped((all) => (on ? all.filter((i) => i !== n) : [...all, n]));
      refresh();
    },
    onError: refused,
  });
  // Stopped here: the way back stays on screen until it is left.
  const [stopped, setStopped] = useState<string[]>([]);

  const s = subject.data;
  const name = s ? subjectName(s, t) : "";
  return (
    <Screen>
      <Stack.Screen options={{ title: name }} />
      {!s ? (
        <SkeletonRows />
      ) : (
        <>
          <Card>
            <Label>{t("delivery.label")}</Label>
            <View style={styles.choices} accessibilityRole="radiogroup">
              {DELIVERIES.map((d) => {
                const on = s.delivery === d;
                return (
                  <Pressable
                    key={d}
                    accessibilityRole="radio"
                    accessibilityState={{ checked: on, disabled: setDelivery.isPending }}
                    disabled={setDelivery.isPending}
                    onPress={() => setDelivery.mutate({ delivery: d })}
                    style={[
                      styles.choice,
                      {
                        borderColor: on ? theme.accent : theme.line,
                        backgroundColor: on ? theme.accent : "transparent",
                      },
                    ]}
                  >
                    <Text style={[styles.choiceText, { color: on ? theme.accentText : theme.text }]}>
                      {t(`delivery.${d}`)}
                    </Text>
                  </Pressable>
                );
              })}
            </View>
            <Note>
              {s.delivery === "immediate"
                ? t("delivery.immediateInfo")
                : s.delivery === "digest"
                  ? t("delivery.digestInfo", { hour: hourLabel(s.digest_hour) })
                  : t("delivery.silentInfo")}
            </Note>
            {s.delivery === "digest" && (
              <View style={styles.hours}>
                <Button
                  kind="plain"
                  label={t("delivery.earlier")}
                  disabled={setDelivery.isPending}
                  onPress={() =>
                    setDelivery.mutate({ delivery: "digest", digest_hour: (s.digest_hour + 23) % 24 })
                  }
                />
                <Label>{hourLabel(s.digest_hour)}</Label>
                <Button
                  kind="plain"
                  label={t("delivery.later")}
                  disabled={setDelivery.isPending}
                  onPress={() =>
                    setDelivery.mutate({ delivery: "digest", digest_hour: (s.digest_hour + 1) % 24 })
                  }
                />
              </View>
            )}
          </Card>
          {s.unread > 0 && (
            <Button
              kind="plain"
              label={t("markRead")}
              busy={markAll.isPending}
              onPress={() => markAll.mutate()}
            />
          )}
          {(messages.data?.items ?? []).length === 0 && !messages.isLoading && <Note>{t("empty")}</Note>}
          {(messages.data?.items ?? []).map((n) => (
            <View key={n.id} style={styles.message}>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel={n.read_at ? n.title : t("unreadItem", { title: n.title })}
                accessibilityHint={n.read_at ? undefined : t("markOneHint")}
                disabled={!!n.read_at || markOne.isPending}
                onPress={() => markOne.mutate(n.id)}
              >
                <Card style={n.read_at ? undefined : { borderColor: theme.accent }}>
                  <Label>{n.title}</Label>
                  {n.body ? <Note>{n.body}</Note> : null}
                  <Note>{format.relativeTime(new Date(n.created_at), Date.now())}</Note>
                </Card>
              </Pressable>
              {!n.settled && (n.next_reminder_at || stopped.includes(n.id)) && (
                <View style={styles.again}>
                  <View style={{ flex: 1 }}>
                    <Note>
                      {n.next_reminder_at
                        ? t("again.next", {
                            when: format.relativeTime(new Date(n.next_reminder_at), Date.now()),
                          })
                        : t("again.stopped")}
                    </Note>
                  </View>
                  <Button
                    small
                    kind="plain"
                    label={t(n.next_reminder_at ? "again.stop" : "again.start")}
                    busy={remind.isPending && remind.variables?.n === n.id}
                    onPress={() => remind.mutate({ n: n.id, on: !n.next_reminder_at })}
                  />
                </View>
              )}
            </View>
          ))}
        </>
      )}
    </Screen>
  );
}

const styles = StyleSheet.create({
  message: { gap: 6 },
  again: { flexDirection: "row", alignItems: "center", gap: 8, paddingHorizontal: 4 },
  choices: { flexDirection: "row", gap: 8 },
  choice: {
    flex: 1,
    minHeight: 44,
    borderRadius: 12,
    borderWidth: 1,
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: 6,
  },
  choiceText: { fontSize: 14, fontWeight: "600" },
  hours: { flexDirection: "row", alignItems: "center", justifyContent: "space-between" },
});
