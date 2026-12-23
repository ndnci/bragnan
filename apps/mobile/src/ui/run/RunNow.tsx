/** What the assistant is doing now, in a few words, with the way to pause it and to go on (the web's
 *  bubble beside the sphere). */
import { useMutation } from "@tanstack/react-query";
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from "react-native";
import { useTranslations } from "use-intl";
import type { RunView } from "@bragnan/client";
import { currentStage, doing } from "@bragnan/client/stages";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Icon } from "../icons";
import { Button } from "../kit";
import { mix, useTheme } from "../theme";
import { useToolName } from "../toolName";
import type { PhoneStage } from "./stageWords";

function useNow(view: RunView, stages: readonly PhoneStage[], stopping: boolean): string {
  const t = useTranslations("shared.run");
  const tc = useTranslations("chat");
  const toolName = useToolName();
  if (view.phase === "waiting_user" || view.approvals.some((a) => a.status === "pending"))
    return tc("waiting");
  if (view.phase === "paused") return t("paused");
  if (stopping || view.stopping) return t("stopping");
  if (view.concluding) return t("concluding");
  if (view.pausing) return t("pauseRequested");
  if (view.phase === "queued") return t("queued");
  const action = doing(view.steps);
  if (action) return t("doing", { what: toolName(action.tool, action.title) });
  if (view.text) return t("answering");
  const at = stages[currentStage(stages)]?.from;
  return at?.kind === "plan" ? t("doing", { what: at.title }) : t("thinking");
}

export function RunNow({
  runId,
  view,
  stages,
  stopping,
  line = false,
  onError,
}: {
  runId: string;
  view: RunView;
  stages: readonly PhoneStage[];
  /** Asked to stop from here, before the instance says so. */
  stopping: boolean;
  /** On one line beside the small sphere, without a bubble. */
  line?: boolean;
  onError: (error: unknown) => void;
}) {
  const t = useTranslations("shared.run");
  const theme = useTheme();
  const api = useApi();
  const text = useNow(view, stages, stopping);
  const params = { params: { path: { id: runId } } };
  const pause = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/runs/{id}/pause", params)),
    onError,
  });
  const resume = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/runs/{id}/resume", params)),
    onError,
  });
  const { phase } = view;
  const canPause =
    (phase === "running" || phase === "queued") && !view.pausing && !view.stopping && !stopping;
  const tone = phase === "running" || phase === "queued" ? theme.accent : theme.warn;
  return (
    <View
      style={[
        styles.bubble,
        { backgroundColor: mix(tone, theme.surface, 0.08), borderColor: mix(tone, theme.line, 0.3) },
        line && styles.line,
      ]}
    >
      <Text
        accessibilityLiveRegion="polite"
        numberOfLines={line ? 2 : 3}
        style={[styles.text, { color: theme.text }]}
      >
        {text}
      </Text>
      {canPause && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t("pause")}
          accessibilityState={{ busy: pause.isPending }}
          disabled={pause.isPending}
          hitSlop={8}
          onPress={() => pause.mutate()}
          style={({ pressed }) => [styles.pause, { opacity: pressed ? 0.6 : 1 }]}
        >
          {pause.isPending ? (
            <ActivityIndicator size="small" color={theme.muted} />
          ) : (
            <Icon name="pause" size={18} color={theme.muted} />
          )}
        </Pressable>
      )}
      {phase === "paused" && (
        <Button small label={t("resume")} busy={resume.isPending} onPress={() => resume.mutate()} />
      )}
    </View>
  );
}

/** Beside the small sphere once the answer is there, as on the web. */
export function RunDone({ view }: { view: RunView }) {
  const t = useTranslations("shared.run");
  const theme = useTheme();
  const count = view.steps.filter((s) => s.tool && s.tool !== "update_plan").length;
  return (
    <Text accessibilityLiveRegion="polite" numberOfLines={2} style={[styles.text, { color: theme.text }]}>
      {count > 0 ? t("done", { count }) : t("success")}
    </Text>
  );
}

const styles = StyleSheet.create({
  bubble: {
    alignSelf: "center",
    maxWidth: "100%",
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    borderWidth: 1,
    borderRadius: 20,
    paddingHorizontal: 16,
    paddingVertical: 6,
  },
  line: { alignSelf: "flex-start", minHeight: 40, paddingVertical: 3 },
  text: { flexShrink: 1, fontSize: 14.5, lineHeight: 20 },
  pause: { width: 30, height: 30, alignItems: "center", justifyContent: "center", marginEnd: -6 },
});
