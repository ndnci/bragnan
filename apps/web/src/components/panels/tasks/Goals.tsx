"use client";

import { MOST_TURNS, isOver, lastRun, stateOf, whyOf, type Goal } from "@bragnan/client/goals";
import { Button, NumberInput, Progress, Textarea } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { ApiError } from "@bragnan/sdk";
import { IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { useCan } from "@/lib/access";
import { useCreateGoal, useDeleteGoal, useGoals } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { DisabledReason, SubmitButton, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { GoalBadge, useGoalActions } from "../../goals/meta";
import { OpenOption } from "../OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";

/** Turns of a goal, when nobody says how many (`crates/agent/src/goals.rs`). */
const TURNS = 10;

/** Tasks → Goals (ADR-0193): what the assistant keeps at by itself, turn after turn. */
export function Goals() {
  const t = useTranslations("goals");
  const tc = useTranslations();
  const { data, error } = useGoals();
  const [adding, setAdding] = useState(false);
  const allowed = useCan("automations");
  const off = data ? !data.on : false;
  return (
    <Card
      id="goals"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={off ? t("offShort") : allowed ? null : t("why.role")}>
          <Button
            size="xs"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            disabled={off || !allowed}
            onClick={() => setAdding(true)}
          >
            {t("new")}
          </Button>
        </DisabledReason>
      }
    >
      {off && (
        <Alert color="yellow">
          <div className="flex flex-col items-start gap-2">
            {t("off")}
            <OpenOption section="features" />
          </div>
        </Alert>
      )}
      {error ? (
        <Alert color="red">{errorMessage(error, tc)}</Alert>
      ) : !data ? (
        <ListSkeleton />
      ) : !data.goals.length ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
          {data.goals.map((g) => (
            <GoalRow key={g.id} goal={g} off={off} />
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("new")}>
        <NewGoal onClose={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function GoalRow({ goal: g, off }: { goal: Goal; off: boolean }) {
  const tips = useTranslations("tips");
  const t = useTranslations("goals");
  const go = useUi((s) => s.go);
  const actions = useGoalActions(g);
  const remove = useDeleteGoal();
  const notify = useNotify();
  const why = whyOf(g);
  const last = lastRun(g);
  const over = isOver(g);
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line px-3 py-3" data-testid="goal">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 break-words text-sm font-medium">{g.goal}</p>
          {g.done_when && (
            <p className="m-0 break-words text-xs text-muted">{t("doneWhen", { when: g.done_when })}</p>
          )}
        </div>
        <GoalBadge goal={g} />
      </div>
      <div className="flex items-center gap-3">
        <Progress
          className="flex-1"
          size="sm"
          color={g.state === "reached" ? "green" : "accent"}
          value={(100 * g.turns) / g.max_turns}
          aria-label={t("turn", { turn: g.turns, turns: g.max_turns })}
        />
        <span className="shrink-0 text-xs text-muted">
          {t("turn", { turn: g.turns, turns: g.max_turns })}
        </span>
      </div>
      {why && (
        <Alert color={g.state === "paused" ? "yellow" : "blue"} p="xs">
          {t(`why.${why}`)}
        </Alert>
      )}
      {g.note && (
        <p className="m-0 text-xs">
          <span className="text-muted">{t("check")}</span> {g.note}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        {last && (
          <Button
            size="xs"
            variant={stateOf(g) === "asking" ? "filled" : "default"}
            onClick={() => go({ panel: null, request: last })}
          >
            {t(stateOf(g) === "asking" ? "answer" : "open")}
          </Button>
        )}
        {!over && g.state !== "paused" && (
          <Explained info={tips("goal.pause")}>
            <Button size="xs" variant="default" loading={actions.busy === "pause"} onClick={actions.pause}>
              {t("pause")}
            </Button>
          </Explained>
        )}
        {g.state === "paused" && g.turns < MOST_TURNS && (
          <DisabledReason
            info={tips(g.turns >= g.max_turns ? "goal.more" : "goal.resume")}
            reason={off ? t("offShort") : null}
          >
            <Button
              size="xs"
              variant="default"
              disabled={off}
              loading={actions.busy === "resume"}
              onClick={actions.resume}
            >
              {t(g.turns >= g.max_turns ? "more" : "resume")}
            </Button>
          </DisabledReason>
        )}
        {over ? (
          <Button
            size="xs"
            variant="subtle"
            color="red"
            loading={remove.isPending}
            onClick={async () => {
              if (await confirmAction({ message: t("deleteConfirm"), confirmLabel: t("delete") }))
                remove.mutate(g.id, { onError: notify.error });
            }}
          >
            {t("delete")}
          </Button>
        ) : (
          <Explained info={tips("goal.stop")}>
            <Button
              size="xs"
              variant="subtle"
              color="red"
              loading={actions.busy === "stop"}
              onClick={actions.stop}
            >
              {t("stop")}
            </Button>
          </Explained>
        )}
      </div>
    </li>
  );
}

function NewGoal({ onClose }: { onClose: () => void }) {
  const t = useTranslations("goals");
  const tc = useTranslations();
  const notify = useNotify();
  const create = useCreateGoal();
  const [goal, setGoal] = useState("");
  const [when, setWhen] = useState("");
  const [turns, setTurns] = useState<string | number>(TURNS);
  const errs = fieldErrors(create.error, tc);
  const tooMany =
    create.error instanceof ApiError &&
    create.error.fields.some((f) => f.field === "goal" && f.code === "too_many");
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { goal: goal.trim(), done_when: when.trim() || null, turns: Number(turns) || TURNS },
          {
            onSuccess: () => {
              notify.saved(t("begun"));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <Textarea
        label={t("form.goal")}
        description={t("form.goalHint")}
        placeholder={t("form.goalExample")}
        required
        autosize
        minRows={2}
        maxRows={8}
        maxLength={2000}
        value={goal}
        error={tooMany ? t("tooMany") : errs.goal}
        onChange={(e) => setGoal(e.currentTarget.value)}
      />
      <Textarea
        label={t("form.when")}
        description={t("form.whenHint")}
        placeholder={t("form.whenExample")}
        autosize
        minRows={2}
        maxRows={6}
        maxLength={2000}
        value={when}
        error={errs.done_when}
        onChange={(e) => setWhen(e.currentTarget.value)}
      />
      <NumberInput
        label={t("form.turns")}
        description={t("form.turnsHint")}
        min={1}
        max={MOST_TURNS}
        allowDecimal={false}
        value={turns}
        error={errs.turns}
        onChange={setTurns}
      />
      <FormActions onCancel={onClose}>
        <SubmitButton loading={create.isPending} disabled={!goal.trim()} reason={t("form.needsGoal")}>
          {t("begin")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
