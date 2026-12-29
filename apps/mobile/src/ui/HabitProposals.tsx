/**
 * What the person does each time and could decide once (ADR-0134): a tool they always approve, messages they
 * never open, a limit that keeps stopping their requests (ADR-0223). Bragnan only proposes; "no" is for good, and nothing shows when there is nothing to say.
 */
import { StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap, type components } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { Actions, Button, Card, Label, Note, Notice, Title } from "./kit";
import { useTheme } from "./theme";
import { useToolName } from "./toolName";

type Proposal = components["schemas"]["HabitProposal"];

/** What is proposed now. */
export function useHabits() {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    // With the rest of the inbox: pulling it down asks again.
    queryKey: ["inbox", "habits", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/habits")),
  });
}

export function HabitProposals() {
  const t = useTranslations("shared.habits");
  const theme = useTheme();
  const { data } = useHabits();
  if (!data?.proposals.length) return null;
  return (
    <View style={styles.section}>
      <Title>{t("title")}</Title>
      <Card style={styles.lines}>
        {data.proposals.map((p, i) => (
          <View
            key={`${p.kind}:${p.key}`}
            style={[
              styles.line,
              i > 0 && { borderTopWidth: StyleSheet.hairlineWidth, borderColor: theme.line },
            ]}
          >
            <Said proposal={p} />
          </View>
        ))}
      </Card>
    </View>
  );
}

/** `onRaised`: the request that waits at the limit it raises can go on. */
export function HabitProposalCard(props: { proposal: Proposal; onRaised?: () => void }) {
  return (
    <Card>
      <Said {...props} />
    </Card>
  );
}

function Said({ proposal: p, onRaised }: { proposal: Proposal; onRaised?: () => void }) {
  const t = useTranslations("shared.habits");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const toolName = useToolName();
  const answer = useMutation({
    mutationFn: (accept: boolean) =>
      unwrap(api.POST("/api/v1/habits/proposals", { body: { kind: p.kind, key: p.key, accept } })),
    onSuccess: (_, accept) => {
      if (accept && p.limit && !p.limit.asks) onRaised?.();
    },
    onSettled: () => void qc.invalidateQueries({ queryKey: ["inbox"] }),
  });
  const main = p.limit?.changes[0];
  if (p.limit && main)
    return (
      <>
        <Label>{t("limit", { count: p.times, name: t(`fields.${main.field}`) })}</Label>
        {p.limit.changes.map((c) => (
          <Note key={c.field}>
            {`${t(`fields.${c.field}`)} · ${t("change", { now: c.now, then: c.then })}`}
          </Note>
        ))}
        <Note>{t("limitAbout")}</Note>
        <Actions>
          <Button
            small
            label={t(p.limit.asks ? "askAdmin" : onRaised ? "raiseGoOn" : "raise")}
            busy={answer.isPending && answer.variables === true}
            onPress={() => answer.mutate(true)}
          />
          <Button
            small
            kind="neutral"
            label={t("keep")}
            busy={answer.isPending && answer.variables === false}
            onPress={() => answer.mutate(false)}
          />
        </Actions>
        {answer.isError && <Notice tone="danger">{tc("error")}</Notice>}
      </>
    );
  const tool = p.kind === "approval";
  const kind = `kinds.${p.key}`;
  const name = tool ? toolName(p.key, p.title ?? p.key) : t.has(kind) ? t(kind) : p.key;
  return (
    <>
      <Label>{t(tool ? "approval" : "notification", { name, count: p.times })}</Label>
      <Actions>
        <Button
          small
          label={t(tool ? "allow" : "stop")}
          busy={answer.isPending && answer.variables === true}
          onPress={() => answer.mutate(true)}
        />
        <Button
          small
          kind="neutral"
          label={t(tool ? "ask" : "send")}
          busy={answer.isPending && answer.variables === false}
          onPress={() => answer.mutate(false)}
        />
      </Actions>
      {answer.isError && <Notice tone="danger">{tc("error")}</Notice>}
    </>
  );
}

const styles = StyleSheet.create({
  section: { gap: 10 },
  lines: { gap: 0, paddingVertical: 4 },
  line: { gap: 8, paddingVertical: 10 },
});
