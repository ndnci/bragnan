/**
 * The answer of a request, in its card (ADR-0092). While it works its steps are above; once it is
 * over they are at the top of the card, shown or put away as the person last chose, here or on the
 * web: the choice is kept with the account.
 */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { StyleSheet, Text, View } from "react-native";
import { useTranslations } from "use-intl";
import { unwrap, type Schemas } from "@bragnan/sdk";
import type { RunStep } from "@bragnan/client";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "./answer/context";
import { Button, Card } from "./kit";
import { Markdown } from "./Markdown";
import { useTheme } from "./theme";
import { useToolName } from "./toolName";

export function AnswerCard({
  id,
  text,
  steps,
  done,
  ask,
  asking,
}: {
  /** The request it answers. */
  id: string;
  text: string;
  steps: RunStep[];
  done: boolean;
  /** Sends what a form or a choice of the answer says as the next message. */
  ask: (text: string) => void;
  asking: boolean;
}) {
  const t = useTranslations("answer");
  const theme = useTheme();
  const [open, setOpen] = useStepsOpen();
  const hasSteps = done && steps.length > 0;
  return (
    <>
      {!(done && text) && <Steps steps={steps} />}
      {text !== "" && (
        <Card>
          {hasSteps && (
            <View style={styles.head}>
              <Text style={[styles.title, { color: theme.muted }]}>{t("title")}</Text>
              <Button
                kind="plain"
                label={t(open ? "hideSteps" : "showSteps")}
                expanded={open}
                onPress={() => setOpen(!open)}
              />
            </View>
          )}
          {hasSteps && open && <Steps steps={steps} />}
          <AnswerValues id={id} ask={ask} asking={asking}>
            <Markdown source={text} />
          </AnswerValues>
        </Card>
      )}
    </>
  );
}

function Steps({ steps }: { steps: RunStep[] }) {
  const theme = useTheme();
  const toolName = useToolName();
  return steps.map((s) => (
    <Text key={s.id} style={[styles.step, { color: theme.muted }]}>
      {toolName(s.tool, s.title)}
      {s.summary ? ` · ${s.summary}` : ""}
    </Text>
  ));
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
  head: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 8 },
  title: { fontSize: 13, flexShrink: 1 },
  step: { fontSize: 13 },
});
