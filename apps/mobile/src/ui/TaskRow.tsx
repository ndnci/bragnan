/** A task in the list: its box ticks it, its words open its notes; under them, what matters of it as on the web. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import type { Schemas } from "@bragnan/sdk";
import { Icon } from "./icons";
import { Badge, Note } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

type Task = Schemas["TaskRow"];

/** Of the priorities 1 to 4. */
const PRIORITY = [undefined, "muted", "accent", "warn", "danger"] as const;
/** Of the work of the assistant on it. */
const WORK = {
  waiting: "muted",
  working: "accent",
  asking: "warn",
  review: "ok",
  failed: "danger",
  stopped: "muted",
} as const;

/** `2026-12-29`, where the phone is. */
const dayOf = (at: Date) =>
  `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;

/** Past due: an instant that has passed, or a whole day before today. */
function isLate(task: Task): boolean {
  if (!task.due_at || task.status === "done" || task.status === "cancelled") return false;
  const due = new Date(task.due_at);
  return task.due_has_time ? due < new Date() : dayOf(due) < dayOf(new Date());
}

export function TaskRow({
  task,
  labels,
  busy,
  onTick,
}: {
  task: Task;
  labels: Schemas["Label"][];
  busy: boolean;
  onTick: () => void;
}) {
  const t = useTranslations("tasks");
  const ts = useTranslations("shared.tasks");
  const format = useFormatter();
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const done = task.status === "done";
  const over = done || task.status === "cancelled";
  const late = isLate(task);
  const off = !task.can_edit || (task.blocked && !done) || busy;
  const priority = PRIORITY[task.priority];
  const due =
    task.due_at &&
    format.dateTime(
      new Date(task.due_at),
      task.due_has_time ? { dateStyle: "medium", timeStyle: "short" } : { dateStyle: "medium" },
    );
  const facts = [
    task.repeat && t(`repeats.${task.repeat}`),
    task.subtasks_total > 0 && ts("subtasksDone", { done: task.subtasks_done, total: task.subtasks_total }),
    task.created_by_agent && ts("byAgent"),
    task.assignee_agent && !task.work && ts("assignedToAgent"),
    ...labels.filter((l) => task.label_ids.includes(l.id)).map((l) => l.name),
  ].filter(Boolean);
  const more = !!task.notes || task.blocked;
  const title = (
    <Text
      style={[
        styles.title,
        { color: over ? theme.muted : theme.text, textDecorationLine: over ? "line-through" : "none" },
      ]}
    >
      {task.title}
    </Text>
  );
  return (
    <View style={[styles.task, { borderColor: theme.line, backgroundColor: theme.surface }]}>
      <Pressable
        accessibilityRole="checkbox"
        accessibilityState={{ checked: done, disabled: off, busy }}
        accessibilityLabel={done ? t("reopen", { title: task.title }) : t("complete", { title: task.title })}
        accessibilityHint={task.blocked && !done ? ts("blockedInfo") : undefined}
        disabled={off}
        hitSlop={12}
        onPress={onTick}
        style={[
          styles.box,
          {
            borderColor: theme.accent,
            backgroundColor: done ? theme.accent : "transparent",
            opacity: off ? 0.5 : 1,
          },
        ]}
      >
        {done && <Icon name="check" color={theme.accentText} size={18} />}
      </Pressable>
      <Pressable
        accessibilityRole={more ? "button" : undefined}
        accessibilityState={more ? { expanded: open } : undefined}
        disabled={!more}
        onPress={() => setOpen((o) => !o)}
        style={styles.words}
      >
        <View style={styles.head}>
          <View style={styles.words}>{title}</View>
          {more && <Icon name={open ? "first" : "down"} color={theme.muted} size={16} />}
        </View>
        {(due || facts.length > 0) && (
          <Text style={[styles.facts, { color: theme.muted }]}>
            {due && (
              <Text style={late ? { color: theme.danger, fontWeight: "600" } : undefined}>
                {late ? ts("overdue", { date: due }) : t("due", { date: due })}
              </Text>
            )}
            {due && facts.length > 0 ? " · " : ""}
            {facts.join(" · ")}
          </Text>
        )}
        {(priority || task.blocked || task.work || task.has_reminder) && (
          <View style={styles.marks}>
            {priority && (
              <Badge tone={priority} icon="flag">
                {ts(`priorities.${String(task.priority) as "1"}`)}
              </Badge>
            )}
            {task.blocked && (
              <Badge tone="warn" icon="lock">
                {ts("blocked")}
              </Badge>
            )}
            {task.assignee_agent && task.work && (
              <Badge tone={WORK[task.work]} icon="spark">
                {ts(`states.${task.work}`)}
              </Badge>
            )}
            {task.has_reminder && (
              <View accessible accessibilityLabel={ts("hasReminder")}>
                <Icon name="bell" color={theme.muted} size={14} />
              </View>
            )}
          </View>
        )}
        {open && task.blocked && <Note>{ts("blockedInfo")}</Note>}
        {open && task.notes ? <Note strong>{task.notes}</Note> : null}
      </Pressable>
    </View>
  );
}

const styles = StyleSheet.create({
  task: {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: 12,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 14,
    paddingHorizontal: 12,
    paddingVertical: 11,
  },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 2 },
  words: { flex: 1, gap: 4 },
  head: { flexDirection: "row", alignItems: "center", gap: 8 },
  title: { fontSize: 16, lineHeight: 22 },
  facts: { fontSize: 13, lineHeight: 18 },
  marks: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 6 },
});
