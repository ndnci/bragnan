/**
 * Under an answer that was a turn of a goal (ADR-0193): the goal, where it stands, and what may be done with it, as on the web.
 * Nothing under the others.
 */
import { useRouter } from "expo-router";
import { useEffect, useRef } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import {
  MOST_TURNS,
  isOver,
  lastRun,
  stateOf,
  whyOf,
  type Goal,
  type GoalStands,
} from "@bragnan/client/goals";
import { useChangeGoal, useGoals } from "@/goals";
import { useFailure } from "./failure";
import { Icon } from "./icons";
import { Actions, Badge, Button, Note } from "./kit";
import { Text } from "./Text";
import { useTheme } from "./theme";

const TONES = {
  waiting: "accent",
  working: "accent",
  checking: "accent",
  asking: "warn",
  paused: "warn",
  reached: "ok",
  stopped: "muted",
} as const satisfies Record<GoalStands, string>;

export function GoalLine({ runId, done }: { runId: string; done: boolean }) {
  const { data, refetch } = useGoals();
  const wasDone = useRef(done);
  useEffect(() => {
    // It may have been given in this very request.
    if (done && !wasDone.current) void refetch();
    wasDone.current = done;
  }, [done, refetch]);
  const goal = data?.goals.find((g) => g.done.some((d) => d.run_id === runId));
  return goal ? <Line goal={goal} on={data?.on ?? false} runId={runId} /> : null;
}

function Line({ goal: g, on, runId }: { goal: Goal; on: boolean; runId: string }) {
  const t = useTranslations("shared.goals");
  const theme = useTheme();
  const failure = useFailure();
  const router = useRouter();
  const change = useChangeGoal();
  const turn = g.done.find((d) => d.run_id === runId)!;
  // What it is now, and what may be done with it, is under its last turn.
  const last = lastRun(g);
  const here = last === runId;
  const why = here ? whyOf(g) : undefined;
  const said = turn.note ?? (why ? t(`why.${why}`) : null);
  const state = stateOf(g);
  const spent = g.turns >= g.max_turns;
  const act = (action: "pause" | "resume" | "stop") =>
    change.mutate({ id: g.id, action }, { onError: (e: Error) => Alert.alert(failure(e)) });
  const busy = (action: string) => change.isPending && change.variables.action === action;
  const stop = () =>
    Alert.alert(t("stop"), t("stopConfirm"), [
      { text: t("cancel"), style: "cancel" },
      { text: t("stop"), style: "destructive", onPress: () => act("stop") },
    ]);
  return (
    <View accessibilityLabel={t("one")} style={[styles.line, { borderColor: theme.line }]}>
      <View style={styles.head}>
        <Icon name="goal" color={theme.accent} size={18} />
        <View style={styles.words}>
          <Text numberOfLines={2} style={[styles.goal, { color: theme.text }]}>
            {g.goal}
          </Text>
          <Note>{t("turn", { turn: turn.turn, turns: g.max_turns })}</Note>
        </View>
        {here && <Badge tone={TONES[state]}>{t(`states.${state}`)}</Badge>}
      </View>
      {said && <Note>{said}</Note>}
      {!here && last && (
        <Actions end>
          <Button
            kind="neutral"
            small
            label={t("last")}
            accessibilityHint={t("lastInfo")}
            onPress={() => router.push({ pathname: "/chat", params: { request: last } })}
          />
        </Actions>
      )}
      {here && !isOver(g) && (
        <Actions end>
          <Button kind="danger" small label={t("stop")} busy={busy("stop")} onPress={stop} />
          {g.state !== "paused" ? (
            <Button
              kind="neutral"
              small
              icon="pause"
              label={t("pause")}
              busy={busy("pause")}
              onPress={() => act("pause")}
            />
          ) : (
            on &&
            g.turns < MOST_TURNS && (
              <Button
                kind="light"
                small
                icon="resume"
                label={t(spent ? "more" : "resume")}
                accessibilityHint={t(spent ? "moreInfo" : "resumeInfo")}
                busy={busy("resume")}
                onPress={() => act("resume")}
              />
            )
          )}
        </Actions>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  line: { gap: 8, marginTop: 4, paddingTop: 12, borderTopWidth: StyleSheet.hairlineWidth },
  head: { flexDirection: "row", alignItems: "flex-start", gap: 8 },
  words: { flex: 1, gap: 2 },
  goal: { fontSize: 14, fontWeight: "600" },
});
