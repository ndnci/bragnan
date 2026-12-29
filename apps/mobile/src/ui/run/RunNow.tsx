/** What the assistant is doing now, in a few words, with the way to pause it and to go on (the web's
 *  bubble beside the sphere). */
import { useMutation, useQuery } from "@tanstack/react-query";
import { ActivityIndicator, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { RunView } from "@bragnan/client";
import { currentStage, doing } from "@bragnan/client/stages";
import { waitsWords } from "@bragnan/client/urgent";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { BlockedNote } from "../Blocked";
import { Icon } from "../icons";
import { Button } from "../kit";
import { mix, useTheme } from "../theme";
import { useToolName } from "../toolName";
import { Said } from "./Bubble";
import type { PhoneStage } from "./stageWords";
import { Text } from "@/ui/Text";

/** The step that waits for a place (ADR-0142). */
const heldStep = (view: RunView) => view.steps.findLast((s) => s.status === "running" && s.blocked);

/** What a request waits for: a step without a place, or its own turn, asked for while it is queued. */
export function RunHeld({ runId, view }: { runId: string; view: RunView }) {
  const api = useApi();
  const queued = view.phase === "queued";
  const run = useQuery({
    queryKey: ["runs", "waits", runId],
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id: runId } } })),
    enabled: queued,
    refetchInterval: 10_000,
  });
  const step = heldStep(view);
  if (view.stopping) return null;
  if (step?.blocked) return <BlockedNote blocked={step.blocked} since={step.since} />;
  if (queued && run.data?.status === "queued" && run.data.waits)
    return <BlockedNote blocked={run.data.waits} since={run.data.created_at} />;
  return null;
}

/** Whether it asks the person something, with a card of its own. */
const asksOf = (view: RunView) => view.approvals.some((a) => a.status === "pending");

function useNow(view: RunView, stages: readonly PhoneStage[], stopping: boolean): string {
  const t = useTranslations("shared.run");
  const tc = useTranslations("chat");
  const toolName = useToolName();
  if (view.phase === "waiting_user" || asksOf(view)) return tc("waiting");
  if (view.givesWay && !stopping && !view.stopping) {
    const { key, request } = waitsWords(view.givesWay);
    return t(key, { request });
  }
  if (view.phase === "paused") return t("paused");
  if (stopping || view.stopping) return t("stopping");
  if (view.concluding) return t("concluding");
  if (view.pausing) return t("pauseRequested");
  if (view.phase === "queued") return t("queued");
  if (heldStep(view)) return t("held");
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
  onAsks,
  onError,
}: {
  runId: string;
  view: RunView;
  stages: readonly PhoneStage[];
  /** Asked to stop from here, before the instance says so. */
  stopping: boolean;
  /** Beside the small sphere, as a message of its own. */
  line?: boolean;
  /** Leads to what waits for the person, further down. */
  onAsks?: () => void;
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
  /** Why it waits, and that it goes on by itself: nothing of it is cut. */
  const explains = Boolean(view.givesWay) && !stopping && !view.stopping;
  const canPause =
    (phase === "running" || phase === "queued") && !view.pausing && !view.stopping && !stopping;
  const tone = phase === "running" || phase === "queued" ? theme.accent : theme.warn;
  const ways = (
    <>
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
        <Button
          small
          kind="light"
          icon="resume"
          label={t(view.givesWay ? "resumeNow" : "resume")}
          busy={resume.isPending}
          onPress={() => resume.mutate()}
        />
      )}
    </>
  );
  const leads = onAsks && asksOf(view);
  if (line)
    return (
      <Said text={text} tone={tone} open={explains}>
        {ways}
        {leads && (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={text}
            hitSlop={8}
            onPress={onAsks}
            style={({ pressed }) => [styles.pause, { opacity: pressed ? 0.6 : 1 }]}
          >
            <Icon name="down" size={18} color={theme.muted} />
          </Pressable>
        )}
      </Said>
    );
  const look = [
    styles.bubble,
    { backgroundColor: mix(tone, theme.surface, 0.08), borderColor: mix(tone, theme.line, 0.3) },
  ];
  const words = (
    <Text
      accessibilityLiveRegion="polite"
      numberOfLines={explains ? undefined : 3}
      style={[styles.text, { color: theme.text }]}
    >
      {text}
    </Text>
  );
  if (leads)
    return (
      <Pressable
        accessibilityRole="button"
        onPress={onAsks}
        style={({ pressed }) => [look, { opacity: pressed ? 0.6 : 1 }]}
      >
        {words}
        <Icon name="down" size={18} color={theme.muted} />
      </Pressable>
    );
  return (
    <View style={look}>
      {words}
      {ways}
    </View>
  );
}

/** Beside the small sphere once the answer is there, as on the web. */
export function RunDone({ view }: { view: RunView }) {
  const t = useTranslations("shared.run");
  const theme = useTheme();
  const count = view.steps.filter((s) => s.tool && s.tool !== "update_plan").length;
  return <Said text={count > 0 ? t("done", { count }) : t("success")} tone={theme.accent} />;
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
  text: { flexShrink: 1, fontSize: 14.5, lineHeight: 20 },
  pause: { width: 30, height: 30, alignItems: "center", justifyContent: "center", marginEnd: -6 },
});
