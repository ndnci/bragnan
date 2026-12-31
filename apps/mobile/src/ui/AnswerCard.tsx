/**
 * The answer of a request, in its card (ADR-0092). While it works its steps are above; once it is
 * over they are at the top of the card, shown or put away as the person last chose, here or on the
 * web: the choice is kept with the account. The card is in two parts, one under the other: its head stays at
 * the top of the screen while the rest is read.
 */
import { useRouter } from "expo-router";
import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Pressable, StyleSheet, View, type HostInstance } from "react-native";
import { useTranslations } from "use-intl";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { isTerminal, withoutChoices, type RunView } from "@bragnan/client";
import { canBeApp } from "@bragnan/client/answerApp";
import { useApi, useApp } from "@/state";
import { useLayout } from "../layout";
import { AnswerValues, type Ask, type Compared } from "./answer/context";
import { CopyAnswer } from "./answer/CopyAnswer";
import { Dislike } from "./answer/Dislike";
import { ReportAnswer } from "./answer/ReportAnswer";
import { GoalLine } from "./GoalLine";
import { Icon } from "./icons";
import { Button, Card } from "./kit";
import { MakeApp } from "./MakeApp";
import { Markdown } from "./Markdown";
import type { Again } from "./run/MessageMenu";
import { RunSteps } from "./run/RunSteps";
import type { PhoneStage } from "./run/stageWords";
import { mix, useTheme } from "./theme";
import { Text } from "@/ui/Text";

const over = (view: RunView) => isTerminal(view.phase) && view.text !== "";
const stepped = (view: RunView) => view.steps.length > 0 || view.plan.length > 0;

/** What is under each head, for the picture its button takes: the two are apart in the list of the conversation. */
const sheets = new Map<string, HostInstance>();

/** The top of the card, with the way to its steps, to copy it and to the whole screen; nothing until there is an answer. */
export function AnswerHead({ id, view, again }: { id: string; view: RunView; again?: Again }) {
  const t = useTranslations("answer");
  const tr = useTranslations("shared.reading");
  const tm = useTranslations("shared.message.again");
  const router = useRouter();
  const theme = useTheme();
  const [open, setOpen] = useStepsOpen();
  if (view.text === "") return null;
  return (
    <View
      style={[
        styles.head,
        { backgroundColor: theme.surface, borderColor: theme.line, borderBottomColor: theme.line },
      ]}
    >
      <Text numberOfLines={1} style={[styles.title, { color: theme.text }]}>
        {t("title")}
      </Text>
      {over(view) && (
        <View style={styles.actions}>
          <CopyAnswer id={id} text={view.text} sheet={() => sheets.get(id)} />
          {again && (again.goesOn || again.anew) && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={tm("name")}
              accessibilityHint={tm(again.goesOn ? "goesOn" : "about")}
              hitSlop={4}
              onPress={() => again.launch(!again.goesOn)}
              style={styles.round}
            >
              <Icon name="refresh" color={theme.muted} size={20} />
            </Pressable>
          )}
          {stepped(view) && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t(open ? "hideSteps" : "showSteps")}
              accessibilityState={{ expanded: open }}
              hitSlop={4}
              onPress={() => setOpen(!open)}
              style={[styles.round, open && { backgroundColor: mix(theme.accent, theme.surface, 0.14) }]}
            >
              <Icon name="details" color={open ? theme.accent : theme.muted} size={20} />
            </Pressable>
          )}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={tr("full")}
            hitSlop={4}
            onPress={() => router.push({ pathname: "/answer/[id]", params: { id } })}
            style={styles.round}
          >
            <Icon name="full" color={theme.muted} size={20} />
          </Pressable>
        </View>
      )}
    </View>
  );
}

export function AnswerCard({
  id,
  question,
  view,
  stages,
  ask,
  asking,
  followed,
  compared,
}: {
  /** The request it answers. */
  id: string;
  /** What was asked. */
  question: string;
  view: RunView;
  stages: readonly PhoneStage[];
  /** Sends what a form or a choice of the answer says as the next message. */
  ask: Ask;
  asking: boolean;
  /** Something else was asked after it. */
  followed: boolean;
  compared?: Compared;
}) {
  const theme = useTheme();
  const [open] = useStepsOpen();
  const { text, steps } = view;
  const done = isTerminal(view.phase);
  const choices = view.phase === "succeeded" ? view.choices : null;
  const canMakeApp = useMemo(() => done && canBeApp(text), [done, text]);
  return (
    <>
      {text !== "" && (
        <Card style={styles.body}>
          {over(view) && stepped(view) && open && <RunSteps runId={id} stages={stages} steps={steps} />}
          {/* Kept as a view of its own: a picture is taken of it. */}
          <View
            ref={(sheet) => {
              if (sheet) sheets.set(id, sheet);
              return () => void sheets.delete(id);
            }}
            collapsable={false}
            style={{ backgroundColor: theme.surface }}
          >
            <AnswerValues
              id={id}
              ask={ask}
              asking={asking}
              written={done}
              over={followed}
              compared={compared}
            >
              <Markdown source={followed ? text : withoutChoices(text, choices ?? [])} writing={!done} />
            </AnswerValues>
          </View>
          {canMakeApp && <MakeApp runId={id} />}
          <GoalLine runId={id} done={done} />
          {done && (
            <View style={styles.says}>
              {view.phase === "succeeded" && (
                <Dislike question={question} over={followed} ask={ask} asking={asking} />
              )}
              <ReportAnswer text={text} />
            </View>
          )}
        </Card>
      )}
      {choices && !followed && <GoOn choices={choices} ask={ask} asking={asking} />}
    </>
  );
}

/** It stopped before its end: the answers it offers, or asking it to go on from there. */
function GoOn({ choices, ask, asking }: { choices: readonly string[]; ask: Ask; asking: boolean }) {
  const t = useTranslations("shared.run");
  const [picked, setPicked] = useState<string | null>(null);
  return (
    <View accessibilityLabel={t("goOnLabel")} style={styles.goOn}>
      {(choices.length > 0 ? choices : [t("goOn")]).map((answer) => (
        <Button
          key={answer}
          kind="plain"
          small
          label={answer}
          busy={asking && picked === answer}
          disabled={asking}
          onPress={() => {
            setPicked(answer);
            ask(answer);
          }}
        />
      ))}
    </View>
  );
}

type Me = Schemas["MeDto"];

/** The choice, changed at once here and put back if the instance could not keep it. */
function useStepsOpen(): [boolean, (open: boolean) => void] {
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const key = ["me", instance?.id];
  const me = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const save = useMutation({
    mutationFn: (steps_open: boolean) =>
      unwrap(api.PATCH("/api/v1/me", { body: { preferences: { steps_open } } })),
    onMutate: async (steps_open) => {
      await qc.cancelQueries({ queryKey: key });
      const before = qc.getQueryData<Me>(key);
      if (before)
        qc.setQueryData<Me>(key, {
          ...before,
          user: { ...before.user, preferences: { ...before.user.preferences, steps_open } },
        });
      return { before };
    },
    onSuccess: (after) => qc.setQueryData(key, after),
    onError: (_, __, context) => context?.before && qc.setQueryData(key, context.before),
  });
  // An arrangement somebody made says it itself (ADR-0259).
  const { layout } = useLayout();
  // An instance not updated yet has no preferences: the steps start put away, as on the web.
  const open = me.data?.user.preferences?.steps_open ?? false;
  return [layout.made ? layout.made.steps === "open" : open, save.mutate];
}

const styles = StyleSheet.create({
  head: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    gap: 8,
    minHeight: 44,
    paddingHorizontal: 14,
    paddingVertical: 5,
    borderWidth: StyleSheet.hairlineWidth,
    borderTopStartRadius: 14,
    borderTopEndRadius: 14,
  },
  // Over the line of the head: between two views, a phone may leave a gap thinner than a point.
  body: { marginTop: -1, borderTopWidth: 0, borderTopStartRadius: 0, borderTopEndRadius: 0 },
  title: { fontSize: 14, fontWeight: "600", flexShrink: 1 },
  goOn: { flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 10 },
  says: { flexDirection: "row", alignItems: "center", gap: 4 },
  actions: { flexDirection: "row", alignItems: "center", flexShrink: 1 },
  round: { width: 38, height: 38, borderRadius: 10, alignItems: "center", justifyContent: "center" },
});
