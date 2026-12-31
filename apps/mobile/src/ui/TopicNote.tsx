/**
 * Where a request was filed by itself, or could be (ADR-0116): one button to undo or accept it, one for a topic
 * there is and one for a new one. Each teaches where the next ones go, as saying no to a proposal does.
 */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Filed } from "@bragnan/client";
import { unwrap } from "@bragnan/sdk";
import { closeNote, useChoices } from "@/phone";
import { useApi } from "@/state";
import { Icon } from "./icons";
import { Button, Card, Note, Notice } from "./kit";
import { PickList } from "./Pick";
import { Sheet } from "./Sheet";
import { useTheme } from "./theme";
import { TextInput } from "@/ui/Text";

export function TopicNote({
  runId,
  filed,
  onMoved,
}: {
  runId: string;
  filed: Filed;
  /** The next message goes on with that topic. */
  onMoved: (topic: { id: string; title: string }) => void;
}) {
  const t = useTranslations("filed");
  const tc = useTranslations("common");
  const tp = useTranslations("pick");
  const api = useApi();
  const [state, setState] = useState<"said" | "moving">("said");
  const [error, setError] = useState(false);
  const [way, setWay] = useState<"existing" | "new" | null>(null);
  const [topics, setTopics] = useState<{ value: string; label: string }[] | null>(null);
  const [name, setName] = useState("");
  const theme = useTheme();
  const { kind, to, title } = filed.action;
  const kept = useChoices();
  // Nothing before the phone has read what was closed: it would show, then go.
  if (!kept || kept.closedNotes.includes(runId)) return null;
  const choose = async () => {
    setError(false);
    try {
      const all = await unwrap(api.GET("/api/v1/memory/contexts", { params: { query: { limit: 500 } } }));
      setTopics(all.filter((c) => !c.merged_into).map((c) => ({ value: c.id, label: c.title })));
      setWay("existing");
    } catch {
      setError(true);
    }
  };
  const move = async (to: string | { title: string }) => {
    setWay(null);
    setState("moving");
    setError(false);
    try {
      const topic = await unwrap(
        api.POST("/api/v1/runs/{id}/topic", {
          params: { path: { id: runId } },
          body: typeof to === "string" ? { context_id: to } : to,
        }),
      );
      onMoved({ id: topic.context_id, title: topic.title });
      void closeNote(runId);
    } catch {
      setError(true);
      setState("said");
    }
  };
  return (
    <Card style={styles.note}>
      <View style={styles.said}>
        <View style={styles.words}>
          <Note>
            {[t(filed.what, { title: filed.title }), filed.learned && t("learned")].filter(Boolean).join(" ")}
          </Note>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={tp("close")}
          hitSlop={14}
          onPress={() => void closeNote(runId)}
        >
          <Icon name="close" color={theme.muted} size={16} />
        </Pressable>
      </View>
      {error && <Notice tone="danger">{tc("error")}</Notice>}
      <View style={styles.ways}>
        <Button
          small
          kind="plain"
          label={t(kind, { title: title ?? filed.title })}
          busy={state === "moving"}
          onPress={() => void move(to)}
        />
        {filed.stay && (
          <Button
            small
            kind="plain"
            label={t("stay")}
            disabled={state === "moving"}
            onPress={() => void move(filed.stay!)}
          />
        )}
        <Button
          small
          kind="plain"
          label={t("open_existing")}
          disabled={state === "moving"}
          onPress={() => void choose()}
        />
        {typeof to === "string" && (
          <Button
            small
            kind="plain"
            label={t("open_new")}
            disabled={state === "moving"}
            onPress={() => setWay("new")}
          />
        )}
      </View>
      <Sheet
        open={way === "existing"}
        title={t("existing")}
        close={tc("cancel")}
        onClose={() => setWay(null)}
      >
        <PickList options={topics ?? []} chosen={[]} onPick={(id) => void move(id)} />
      </Sheet>
      <Sheet scrolls open={way === "new"} title={t("name")} close={tc("cancel")} onClose={() => setWay(null)}>
        <TextInput
          value={name}
          onChangeText={setName}
          maxLength={200}
          autoFocus
          accessibilityLabel={t("name")}
          style={[styles.name, { color: theme.text, borderColor: theme.line }]}
        />
        <Button
          label={t("create")}
          disabled={!name.trim()}
          onPress={() => void move({ title: name.trim() })}
        />
      </Sheet>
    </Card>
  );
}

const styles = StyleSheet.create({
  // A card of its own: on the sky alone, the planets pass behind its words.
  note: { alignItems: "flex-start" },
  said: { flexDirection: "row", alignItems: "flex-start", gap: 10, alignSelf: "stretch" },
  words: { flex: 1 },
  ways: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  name: { minHeight: 44, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
});
