/** Tasks to do: add one, tick it off, see the done ones on demand. */
import { useState } from "react";
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Button, Field, Note, Notice } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function Tasks() {
  const t = useTranslations("tasks");
  const failure = useFailure();
  const format = useFormatter();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const [title, setTitle] = useState("");
  const [showDone, setShowDone] = useState(false);
  const status = showDone ? "todo,in_progress,done" : "todo,in_progress";
  const tasks = useQuery({
    queryKey: ["tasks", instance?.id, status],
    queryFn: () =>
      unwrap(api.GET("/api/v1/tasks", { params: { query: { status, sort: "due", limit: 200 } } })),
  });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["tasks"] });
  const add = useMutation({
    mutationFn: (text: string) => unwrap(api.POST("/api/v1/tasks", { body: { title: text } })),
    onSuccess: () => {
      setTitle("");
      refresh();
    },
  });
  const toggle = useMutation({
    mutationFn: ({ id, done }: { id: string; done: boolean }) =>
      unwrap(
        api.PATCH("/api/v1/tasks/{id}", {
          params: { path: { id } },
          body: { status: done ? "done" : "todo" },
        }),
      ),
    onSuccess: refresh,
  });
  const failed = add.error ?? toggle.error;
  const list = (tasks.data ?? []).filter((x) => !x.parent_id);

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      keyboardShouldPersistTaps="handled"
      refreshControl={<RefreshControl refreshing={tasks.isFetching} onRefresh={refresh} />}
    >
      <View style={styles.add}>
        <View style={styles.grow}>
          <Field
            label={t("add")}
            placeholder={t("placeholder")}
            value={title}
            onChangeText={setTitle}
            maxLength={500}
            returnKeyType="done"
            onSubmitEditing={() => title.trim() && add.mutate(title.trim())}
          />
        </View>
        <Button
          label="+"
          accessibilityLabel={t("add")}
          busy={add.isPending}
          disabled={!title.trim()}
          onPress={() => add.mutate(title.trim())}
        />
      </View>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      {list.length === 0 && !tasks.isLoading && <Note>{t("empty")}</Note>}
      {tasks.isLoading && <SkeletonRows />}
      {list.map((task) => {
        const done = task.status === "done";
        return (
          <Pressable
            key={task.id}
            accessibilityRole="checkbox"
            accessibilityState={{ checked: done }}
            accessibilityLabel={
              done ? t("reopen", { title: task.title }) : t("complete", { title: task.title })
            }
            onPress={() => toggle.mutate({ id: task.id, done: !done })}
            disabled={!task.can_edit}
            style={[styles.task, { borderColor: theme.line }]}
          >
            <View
              style={[
                styles.box,
                { borderColor: theme.accent, backgroundColor: done ? theme.accent : "transparent" },
              ]}
            >
              {done && <Icon name="check" color={theme.accentText} size={18} />}
            </View>
            <View style={styles.grow}>
              <Text
                style={[
                  styles.title,
                  {
                    color: done ? theme.muted : theme.text,
                    textDecorationLine: done ? "line-through" : "none",
                  },
                ]}
              >
                {task.title}
              </Text>
              {task.due_at && (
                <Note>
                  {t("due", {
                    date: format.dateTime(
                      new Date(task.due_at),
                      task.due_has_time
                        ? { dateStyle: "medium", timeStyle: "short" }
                        : { dateStyle: "medium" },
                    ),
                  })}
                  {task.repeat ? ` · ${t(`repeats.${task.repeat}`)}` : ""}
                </Note>
              )}
            </View>
          </Pressable>
        );
      })}
      <Button
        kind="plain"
        label={showDone ? t("hideDone") : t("showDone")}
        onPress={() => setShowDone((s) => !s)}
      />
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 8 },
  add: { flexDirection: "row", alignItems: "flex-end", gap: 8, marginBottom: 8 },
  grow: { flex: 1 },
  task: {
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    minHeight: 52,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 2 },
  title: { fontSize: 16 },
});
