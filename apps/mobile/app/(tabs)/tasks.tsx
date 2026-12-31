/** Tasks to do, as on the web: the list they are in, the most important first, ticked off with their box. */
import { useState } from "react";
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Button, Field, Note, Notice, Toggle } from "@/ui/kit";
import { Pick } from "@/ui/Pick";
import { SkeletonRows } from "@/ui/Skeleton";
import { TaskRow } from "@/ui/TaskRow";
import { useTheme } from "@/ui/theme";
import { TextInput } from "@/ui/Text";

export default function Tasks() {
  const t = useTranslations("tasks");
  const ts = useTranslations("shared.tasks");
  const failure = useFailure();
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const [title, setTitle] = useState("");
  const [showDone, setShowDone] = useState(false);
  const [place, setPlace] = useState("all");
  const [words, setWords] = useState("");
  const list = place === "all" || place === "inbox" ? null : place;
  const query = {
    place: list ? "list" : place,
    list_id: list ?? undefined,
    q: words.trim() || undefined,
    review: false,
    status: showDone ? undefined : "todo,in_progress",
    sort: "priority",
  };
  const tasks = useQuery({
    queryKey: ["tasks", instance?.id, query],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tasks", { params: { query } })),
    placeholderData: (before) => before,
  });
  const lists = useQuery({
    queryKey: ["tasks", instance?.id, "lists"],
    queryFn: () => unwrap(api.GET("/api/v1/task-lists")),
  });
  const labels = useQuery({
    queryKey: ["tasks", instance?.id, "labels"],
    queryFn: () => unwrap(api.GET("/api/v1/task-labels")),
  });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["tasks"] });
  const add = useMutation({
    mutationFn: (text: string) =>
      unwrap(api.POST("/api/v1/tasks", { body: { title: text, list_id: list ?? undefined } })),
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
  const failed = add.error ?? toggle.error ?? tasks.error;
  const [pulled, setPulled] = useState(false);

  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      keyboardShouldPersistTaps="handled"
      refreshControl={
        <RefreshControl
          refreshing={pulled}
          onRefresh={() => {
            setPulled(true);
            void qc.invalidateQueries({ queryKey: ["tasks"] }).finally(() => setPulled(false));
          }}
        />
      }
    >
      <View style={styles.line}>
        {(lists.data?.length ?? 0) > 0 && (
          <View style={styles.grow}>
            <Pick
              label={ts("place")}
              options={[
                { value: "all", label: ts("places.all") },
                { value: "inbox", label: ts("places.inbox") },
                ...(lists.data ?? []).map((l) => ({ value: l.id, label: l.name })),
              ]}
              chosen={[place]}
              onChange={([one]) => one && setPlace(one)}
            />
          </View>
        )}
        <View style={[styles.search, { borderColor: theme.line, backgroundColor: theme.surface }]}>
          <Icon name="search" color={theme.muted} size={18} />
          <TextInput
            value={words}
            onChangeText={setWords}
            placeholder={ts("search")}
            accessibilityLabel={ts("search")}
            placeholderTextColor={theme.muted}
            returnKeyType="search"
            style={[styles.words, { color: theme.text }]}
          />
        </View>
      </View>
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
      {tasks.data?.length === 0 && <Note>{words.trim() ? ts("noResults") : ts("empty")}</Note>}
      {tasks.isLoading && <SkeletonRows />}
      {tasks.data?.map((task) => (
        <TaskRow
          key={task.id}
          task={task}
          labels={labels.data ?? []}
          busy={toggle.isPending && toggle.variables.id === task.id}
          onTick={() => toggle.mutate({ id: task.id, done: task.status !== "done" })}
        />
      ))}
      <View style={styles.done}>
        <Toggle label={ts("showDone")} value={showDone} onChange={setShowDone} />
        <View style={styles.grow}>
          <Note>{ts("showDone")}</Note>
        </View>
      </View>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  add: { flexDirection: "row", alignItems: "flex-end", gap: 8, marginBottom: 8 },
  done: { flexDirection: "row", alignItems: "center", gap: 10, marginTop: 8 },
  grow: { flex: 1 },
  search: {
    flex: 1,
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    minHeight: 44,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 10,
  },
  words: { flex: 1, fontSize: 16, paddingVertical: 8 },
});
