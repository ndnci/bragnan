/**
 * What the person does each time and could decide once (ADR-0134): a tool they always approve, messages they
 * never open. Bragnan only proposes; "no" is for good, and nothing shows when there is nothing to say.
 */
import { StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap, type components } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Button, Card, Label, Notice, Title } from "./kit";
import { useToolName } from "./toolName";

type Proposal = components["schemas"]["HabitProposal"];

export function HabitProposals() {
  const t = useTranslations("shared.habits");
  const api = useApi();
  const { instance } = useApp();
  const { data } = useQuery({
    // With the rest of the inbox: pulling it down asks again.
    queryKey: ["inbox", "habits", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/habits")),
  });
  if (!data?.proposals.length) return null;
  return (
    <View style={styles.section}>
      <Title>{t("title")}</Title>
      {data.proposals.map((p) => (
        <One key={`${p.kind}:${p.key}`} proposal={p} />
      ))}
    </View>
  );
}

function One({ proposal: p }: { proposal: Proposal }) {
  const t = useTranslations("shared.habits");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const toolName = useToolName();
  const answer = useMutation({
    mutationFn: (accept: boolean) =>
      unwrap(api.POST("/api/v1/habits/proposals", { body: { kind: p.kind, key: p.key, accept } })),
    onSettled: () => void qc.invalidateQueries({ queryKey: ["inbox"] }),
  });
  const tool = p.kind === "approval";
  const kind = `kinds.${p.key}`;
  const name = tool ? toolName(p.key, p.title ?? p.key) : t.has(kind) ? t(kind) : p.key;
  return (
    <Card>
      <Label>{t(tool ? "approval" : "notification", { name, count: p.times })}</Label>
      <View style={styles.answers}>
        <Button
          label={t(tool ? "allow" : "stop")}
          busy={answer.isPending && answer.variables === true}
          onPress={() => answer.mutate(true)}
        />
        <Button
          kind="plain"
          label={t(tool ? "ask" : "send")}
          busy={answer.isPending && answer.variables === false}
          onPress={() => answer.mutate(false)}
        />
      </View>
      {answer.isError && <Notice tone="danger">{tc("error")}</Notice>}
    </Card>
  );
}

const styles = StyleSheet.create({
  section: { gap: 10 },
  answers: { flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 8 },
});
