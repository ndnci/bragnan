/**
 * One subject of the inbox (ADR-0068): its messages, read or not, and how they reach this person
 * (at once, one daily digest, or silently). A push for this subject opens this screen.
 */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap, type components } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { hourLabel, subjectName, wayTo } from "@/subjects";
import { ComingReminders } from "@/ui/ComingReminders";
import { Actions, Button, Card, IconButton, Label, Note, Screen } from "@/ui/kit";
import { Markdown } from "@/ui/Markdown";
import { Pick } from "@/ui/Pick";
import { Segments } from "@/ui/Segments";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { useRefused } from "@/ui/failure";

type Delivery = components["schemas"]["SubjectDelivery"];
const DELIVERIES: Delivery[] = ["immediate", "digest", "silent"];

export default function SubjectScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("inbox");
  const ts = useTranslations("shared.inbox");
  const tk = useTranslations("shared.habits.kinds");
  const router = useRouter();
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

  const remove = useMutation({
    mutationFn: (n: string) =>
      unwrap(api.DELETE("/api/v1/notifications/{id}", { params: { path: { id: n } } })),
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
  const name = s ? subjectName(s, ts) : "";
  return (
    <Screen>
      <Stack.Screen
        options={{
          title: name,
          headerRight:
            s && s.unread > 0
              ? () => (
                  <Button
                    small
                    kind="quiet"
                    icon="checks"
                    label={ts("markRead")}
                    busy={markAll.isPending}
                    onPress={() => markAll.mutate()}
                  />
                )
              : undefined,
        }}
      />
      {!s ? (
        <SkeletonRows />
      ) : (
        <>
          <Card>
            <Label>{t("delivery.label")}</Label>
            <Segments
              label={t("delivery.label")}
              value={s.delivery}
              onChange={(delivery) => setDelivery.mutate({ delivery })}
              options={DELIVERIES.map((d) => ({ value: d, label: t(`delivery.${d}`) }))}
            />
            <Note>
              {s.delivery === "immediate"
                ? t("delivery.immediateInfo")
                : s.delivery === "digest"
                  ? t("delivery.digestInfo", { hour: hourLabel(s.digest_hour) })
                  : t("delivery.silentInfo")}
            </Note>
            {s.delivery === "digest" && (
              <Pick
                label={ts("hour")}
                options={Array.from({ length: 24 }, (_, h) => ({ value: String(h), label: hourLabel(h) }))}
                chosen={[String(s.digest_hour)]}
                onChange={([h]) => setDelivery.mutate({ delivery: "digest", digest_hour: Number(h) })}
              />
            )}
          </Card>
          {s.key === "reminders" && <ComingReminders />}
          {(messages.data?.items ?? []).length === 0 && !messages.isLoading && <Note>{t("empty")}</Note>}
          {(messages.data?.items ?? []).map((n) => {
            const open = wayTo(n.subject);
            const { run } = n.subject as { run?: string };
            // The name is at the top already.
            const named = n.title.trim() === name.trim() && !!n.body;
            return (
              <View key={n.id} style={[styles.message, { borderColor: theme.line }]}>
                <View style={styles.line}>
                  {!n.read_at && <View style={[styles.point, { backgroundColor: theme.accent }]} />}
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={n.read_at ? n.title : t("unreadItem", { title: n.title })}
                    accessibilityHint={n.read_at || open ? undefined : t("markOneHint")}
                    disabled={!!n.read_at && !open}
                    onPress={() => {
                      if (!n.read_at) markOne.mutate(n.id);
                      open?.(router);
                    }}
                    style={styles.said}
                  >
                    <Note>
                      {[
                        tk.has(n.kind as "task.reminder") ? tk(n.kind as "task.reminder") : null,
                        format.relativeTime(new Date(n.created_at), Date.now()),
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </Note>
                    {!named && <Label>{n.title}</Label>}
                    {n.body && !n.markdown ? <Note>{n.body}</Note> : null}
                  </Pressable>
                  <IconButton
                    icon="close"
                    label={`${ts("delete")}: ${n.title}`}
                    busy={remove.isPending && remove.variables === n.id}
                    onPress={() => remove.mutate(n.id)}
                  />
                </View>
                {n.body && n.markdown && <Markdown source={n.body} muted />}
                {run && (
                  <Actions>
                    <Button
                      small
                      label={ts("openRequest")}
                      onPress={() => {
                        if (!n.read_at) markOne.mutate(n.id);
                        router.push({ pathname: "/chat", params: { request: run } });
                      }}
                    />
                  </Actions>
                )}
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
            );
          })}
        </>
      )}
    </Screen>
  );
}

const styles = StyleSheet.create({
  message: { gap: 6, borderBottomWidth: StyleSheet.hairlineWidth, paddingBottom: 10 },
  line: { flexDirection: "row", alignItems: "flex-start", gap: 10 },
  point: { width: 8, height: 8, borderRadius: 4, marginTop: 5 },
  said: { flex: 1, gap: 2 },
  again: { flexDirection: "row", alignItems: "center", gap: 8 },
});
