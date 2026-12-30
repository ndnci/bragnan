"use client";

import { isOver, lastRun, whyOf, type Goal } from "@bragnan/client/goals";
import { Button } from "@mantine/core";
import { IconArrowRight, IconPlayerPause, IconPlayerPlay, IconTargetArrow } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef } from "react";
import { useGoals } from "@/lib/api";
import { useUi } from "@/lib/store";
import { GoalBadge, useGoalActions } from "./meta";
import { Explained } from "../Explain";

/**
 * Under an answer that was a turn of a goal (ADR-0193): the goal, where it stands, and a way to hold it. Nothing
 * under the others.
 */
export function GoalLine({ runId, done }: { runId: string; done: boolean }) {
  const { data, refetch } = useGoals();
  const wasDone = useRef(done);
  useEffect(() => {
    // It may have been given in this very request.
    if (done && !wasDone.current) void refetch();
    wasDone.current = done;
  }, [done, refetch]);
  const goal = data?.goals.find((g) => g.done.some((d) => d.run_id === runId));
  return goal ? <Line goal={goal} runId={runId} /> : null;
}

function Line({ goal: g, runId }: { goal: Goal; runId: string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("goals");
  const go = useUi((s) => s.go);
  const actions = useGoalActions(g);
  const turn = g.done.find((d) => d.run_id === runId)!;
  const last = lastRun(g);
  const here = last === runId;
  const why = here ? whyOf(g) : undefined;
  // What the check said of this very turn.
  const said = turn.note ?? (why ? t(`why.${why}`) : null);
  return (
    <section className="goal-line" aria-label={t("one")} data-testid="goal-line">
      <div className="flex items-start gap-2">
        <IconTargetArrow size={16} stroke={1.7} className="mt-0.5 shrink-0" aria-hidden="true" />
        <div className="min-w-0 flex-1 text-xs">
          <p className="m-0 truncate font-medium" title={g.goal}>
            {g.goal}
          </p>
          <p className="m-0 text-muted">{t("turn", { turn: turn.turn, turns: g.max_turns })}</p>
        </div>
        {here && <GoalBadge goal={g} />}
      </div>
      {said && <p className="m-0 text-xs">{said}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="compact-xs" variant="subtle" onClick={() => go({ panel: "tasks", view: "goals" })}>
          {t("all")}
        </Button>
        {!here && last && (
          <Explained info={tips("goal.last")}>
            <Button
              size="compact-xs"
              variant="default"
              rightSection={<IconArrowRight size={12} aria-hidden="true" />}
              onClick={() => go({ panel: null, request: last })}
            >
              {t("last")}
            </Button>
          </Explained>
        )}
        {here && !isOver(g) && g.state !== "paused" && (
          <Explained info={tips("goal.pause")}>
            <Button
              size="compact-xs"
              variant="default"
              leftSection={<IconPlayerPause size={12} aria-hidden="true" />}
              loading={actions.busy === "pause"}
              onClick={actions.pause}
            >
              {t("pause")}
            </Button>
          </Explained>
        )}
        {here && g.state === "paused" && (
          <Explained info={tips("goal.resume")}>
            <Button
              size="compact-xs"
              variant="default"
              leftSection={<IconPlayerPlay size={12} aria-hidden="true" />}
              loading={actions.busy === "resume"}
              onClick={actions.resume}
            >
              {t("resume")}
            </Button>
          </Explained>
        )}
      </div>
    </section>
  );
}
