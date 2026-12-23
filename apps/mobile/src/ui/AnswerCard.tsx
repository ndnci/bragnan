/**
 * The answer of a request, in its card (ADR-0092). While it works its steps are above; once it is
 * over they are at the top of the card, shown or put away as the person last chose, here or on the
 * web: the choice is kept with the account. The card is in two parts, one under the other: its head stays at
 * the top of the screen while the rest is read.
 */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { isTerminal, type RunView } from "@bragnan/client";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "./answer/context";
import { Button, Card } from "./kit";
import { Markdown } from "./Markdown";
import { RunSteps } from "./run/RunSteps";
import type { PhoneStage } from "./run/stageWords";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

const over = (view: RunView) => isTerminal(view.phase) && view.text !== "";
const stepped = (view: RunView) => view.steps.length > 0 || view.plan.length > 0;

/** The top of the card, with the way to its steps; nothing until there is an answer. */
export function AnswerHead({ view }: { view: RunView }) {
  const t = useTranslations("answer");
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
      <Text style={[styles.title, { color: theme.muted }]}>{t("title")}</Text>
      {over(view) && stepped(view) && (
        <Button
          kind="plain"
          small
          label={t(open ? "hideSteps" : "showSteps")}
          expanded={open}
          onPress={() => setOpen(!open)}
        />
      )}
    </View>
  );
}

export function AnswerCard({
  id,
  view,
  stages,
  ask,
  asking,
}: {
  /** The request it answers. */
  id: string;
  view: RunView;
  stages: readonly PhoneStage[];
  /** Sends what a form or a choice of the answer says as the next message. */
  ask: (text: string) => void;
  asking: boolean;
}) {
  const [open] = useStepsOpen();
  const { text, steps } = view;
  const done = isTerminal(view.phase);
  return (
    <>
      {text !== "" && (
        <Card style={styles.body}>
          {over(view) && stepped(view) && open && <RunSteps stages={stages} steps={steps} />}
          <AnswerValues id={id} ask={ask} asking={asking}>
            <Markdown source={text} writing={!done} />
          </AnswerValues>
        </Card>
      )}
    </>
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
  // An instance not updated yet has no preferences: the steps start put away, as on the web.
  return [me.data?.user.preferences?.steps_open ?? false, save.mutate];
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
  title: { fontSize: 13, flexShrink: 1 },
});
