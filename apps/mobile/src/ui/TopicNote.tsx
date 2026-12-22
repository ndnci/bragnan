/** Where a request was filed by itself, or could be, with one button to undo or accept it (ADR-0116). */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import type { Filed } from "@bragnan/client";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { Button, Note } from "./kit";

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
  const api = useApi();
  const [state, setState] = useState<"said" | "moving" | "over">("said");
  const [error, setError] = useState(false);
  const { kind, to, title } = filed.action;
  if (state === "over") return null;
  const move = async () => {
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
      setState("over");
    } catch {
      setError(true);
      setState("said");
    }
  };
  return (
    <View style={styles.note}>
      <Note>{t(filed.what, { title: filed.title })}</Note>
      {error && <Note tone="danger">{tc("error")}</Note>}
      <Button
        kind="plain"
        label={t(kind, { title: title ?? filed.title })}
        busy={state === "moving"}
        onPress={() => void move()}
      />
    </View>
  );
}

const styles = StyleSheet.create({ note: { alignItems: "flex-start", gap: 4 } });
