/**
 * The same message to several models (ADR-0200): their answers with what each one cost, one press away from the
 * conversation, and the other models to ask.
 */
import { useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { groupModels, modelKey, MOST_COMPARED } from "@bragnan/client/modelChoice";
import { formatMoney } from "@bragnan/client/money";
import { fold } from "@bragnan/client/table";
import { useApi, useApp } from "@/state";
import { Text } from "@/ui/Text";
import { useCurrency, useModels } from "../composer/message";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Button, Field, Note, Notice } from "../kit";
import { SEARCH_FROM } from "../Pick";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";

const OVER = ["succeeded", "failed", "cancelled"];

export function CompareModels({
  runId,
  onStarted,
  onGo,
  onClose,
}: {
  runId: string;
  /** The requests of the answers that begin. */
  onStarted: (ids: string[]) => void;
  /** Goes on with another answer. */
  onGo: (id: string) => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.message.compare");
  const tm = useTranslations("shared.models");
  const ts = useTranslations("shared");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const failure = useFailure();
  const { choice } = useModels(null);
  const key = ["compared", instance?.id, runId];
  const answers = useQuery({
    queryKey: key,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/compare", { params: { path: { id: runId } } })),
    refetchInterval: (query) => (query.state.data?.some((a) => !OVER.includes(a.status)) ? 2500 : false),
  });
  const [picked, setPicked] = useState<string[]>([]);
  const [search, setSearch] = useState("");
  const models = choice?.models ?? [];
  const words = fold(search).split(/\s+/).filter(Boolean);
  const found = models.filter((m) => words.every((w) => fold(`${m.provider_label} ${m.model}`).includes(w)));
  const chosen = models.filter((m) => picked.includes(modelKey(m)));
  const room = MOST_COMPARED - (answers.data ?? []).filter((a) => !OVER.includes(a.status)).length;
  const ask = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/v1/runs/{id}/compare", {
          params: { path: { id: runId } },
          body: { models: chosen.map((m) => ({ provider_id: m.provider_id, model: m.model })) },
        }),
      ),
    onSuccess: (started) => {
      setPicked([]);
      onStarted(started.map((r) => r.id));
      void qc.invalidateQueries({ queryKey: key });
    },
  });
  const press = (id: string) =>
    setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : p.length < room ? [...p, id] : p));
  return (
    <Sheet open title={t("menu")} close={tp("close")} onClose={onClose}>
      <ScrollView keyboardShouldPersistTaps="handled" style={styles.list}>
        {(answers.data?.length ?? 0) > 1 &&
          answers.data?.map((a) => (
            <OneAnswer key={a.run_id} answer={a} here={a.run_id === runId} onGo={() => onGo(a.run_id)} />
          ))}
        {choice && !choice.allowed ? (
          <Note>{ts(choice.off_by === "workspace" ? "modelOffHere" : "modelOffInstance")}</Note>
        ) : (
          <>
            <Note>{t("about")}</Note>
            <Text style={[styles.group, { color: theme.muted }]}>{t("pick")}</Text>
            {models.length >= SEARCH_FROM && (
              <Field label={tp("search")} value={search} onChangeText={setSearch} />
            )}
            {choice && models.length === 0 && <Note>{tm("none")}</Note>}
            {groupModels(found).map((g) => (
              <View key={g.provider_id}>
                <Text style={[styles.group, { color: theme.muted }]}>{g.label}</Text>
                {g.models.map((m) => {
                  const id = modelKey(m);
                  const on = picked.includes(id);
                  const off = !on && picked.length >= room;
                  return (
                    <Pressable
                      key={m.model}
                      accessibilityRole="checkbox"
                      accessibilityState={{ checked: on, disabled: off }}
                      disabled={off}
                      onPress={() => press(id)}
                      style={[styles.model, { borderColor: theme.line, opacity: off ? 0.5 : 1 }]}
                    >
                      <Text style={[styles.name, { color: on ? theme.accent : theme.text }]}>{m.model}</Text>
                      {on && <Icon name="check" size={20} color={theme.accent} />}
                    </Pressable>
                  );
                })}
              </View>
            ))}
            {models.length > 0 && found.length === 0 && <Note>{tp("nothing")}</Note>}
          </>
        )}
      </ScrollView>
      {ask.isError && (
        <Notice tone="danger">
          {ask.error instanceof ApiError && ask.error.code === "conflict" ? t("waiting") : failure(ask.error)}
        </Notice>
      )}
      {ask.isSuccess && <Note>{t("started", { count: ask.data.length })}</Note>}
      {choice?.allowed && (
        <Button
          label={t("ask")}
          disabled={chosen.length === 0}
          busy={ask.isPending}
          onPress={() => ask.mutate()}
        />
      )}
    </Sheet>
  );
}

/** One answer: its model, where it is at, what it cost. */
function OneAnswer({
  answer: a,
  here,
  onGo,
}: {
  answer: Schemas["ComparedAnswer"];
  here: boolean;
  onGo: () => void;
}) {
  const t = useTranslations("shared.message.compare");
  const theme = useTheme();
  const format = useFormatter();
  const currency = useCurrency();
  const over = OVER.includes(a.status);
  const facts = !over
    ? [t("writing")]
    : a.status !== "succeeded"
      ? [t(a.status === "failed" ? "failed" : "stopped")]
      : [
          here && t("here"),
          currency && a.spent_micros > 0 && formatMoney(format, a.spent_micros, currency),
          format.number(Math.max(1, Math.round(a.worked_ms / 1000)), { style: "unit", unit: "second" }),
        ].filter((x) => typeof x === "string");
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={here ? undefined : t("keep")}
      accessibilityState={{ selected: here, disabled: here || a.status !== "succeeded" }}
      disabled={here || a.status !== "succeeded"}
      onPress={onGo}
      style={[styles.model, { borderColor: theme.line }]}
    >
      <View style={styles.fill}>
        <Text style={[styles.name, { color: here ? theme.accent : theme.text }]}>
          {a.model ?? t("usual")}
        </Text>
        <Note>{facts.join(" · ")}</Note>
      </View>
      {here ? (
        <Icon name="check" size={20} color={theme.accent} />
      ) : (
        a.status === "succeeded" && <Icon name="next" size={18} color={theme.muted} />
      )}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  list: { flexGrow: 0, flexShrink: 1 },
  fill: { flex: 1 },
  name: { flex: 1, fontSize: 16, lineHeight: 22 },
  group: { fontSize: 13, fontWeight: "600", paddingTop: 10, paddingBottom: 2 },
  model: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    paddingVertical: 8,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
});
