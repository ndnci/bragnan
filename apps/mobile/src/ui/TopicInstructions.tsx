/** What Bragnan follows in the topic the next message goes on with (ADR-0257): read there, and changed. */
import { useState } from "react";
import { ScrollView, StyleSheet } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { MOST_FILES, MOST_WORDS } from "@bragnan/client/guidance";
import { modelKey } from "@bragnan/client/modelChoice";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useModels } from "./composer/message";
import { useFailure } from "./failure";
import { Button, Field, Note, Notice } from "./kit";
import { Pick } from "./Pick";
import { Sheet } from "./Sheet";
import { SkeletonRows } from "./Skeleton";
import { useToolName } from "./toolName";

type Guidance = Schemas["GuidanceView"];

/** The value of the list that leaves the model of every other topic. */
const USUAL = "";

export function useTopicGuidance(topic: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["guidance", instance?.id, topic],
    queryFn: () =>
      unwrap(api.GET("/api/v1/memory/contexts/{id}/guidance", { params: { path: { id: topic } } })),
  });
}

export function TopicInstructions({
  topic,
  title,
  open,
  onClose,
}: {
  topic: string;
  title: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("shared.guidance");
  const tc = useTranslations("common");
  const failure = useFailure();
  const guidance = useTopicGuidance(topic);
  return (
    <Sheet open={open} title={t("editWho", { name: title })} close={tc("cancel")} onClose={onClose}>
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.fields}>
        {guidance.data ? (
          <Fields
            key={guidance.data.updated_at ?? "new"}
            topic={topic}
            saved={guidance.data}
            onDone={onClose}
          />
        ) : guidance.isError ? (
          <Notice tone="danger">{failure(guidance.error)}</Notice>
        ) : (
          <SkeletonRows />
        )}
      </ScrollView>
    </Sheet>
  );
}

function Fields({ topic, saved, onDone }: { topic: string; saved: Guidance; onDone: () => void }) {
  const t = useTranslations("shared.guidance");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const failure = useFailure();
  const toolName = useToolName();
  const { choice } = useModels(null);
  const kept =
    saved.provider_id && saved.model
      ? modelKey({ provider_id: saved.provider_id, model: saved.model })
      : USUAL;
  const [words, setWords] = useState(saved.words);
  const [model, setModel] = useState(kept);
  const [files, setFiles] = useState(saved.files.map((f) => f.id));
  const [off, setOff] = useState(saved.tools_off);
  const tools = useQuery({
    queryKey: ["tools", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/tools")),
  });
  const listed = useQuery({
    queryKey: ["files", instance?.id, "guidance"],
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: {} } })),
  });
  const save = useMutation({
    mutationFn: () => {
      const picked = choice?.models.find((m) => modelKey(m) === model);
      return unwrap(
        api.PUT("/api/v1/memory/contexts/{id}/guidance", {
          params: { path: { id: topic } },
          body: {
            words,
            files,
            tools_off: off,
            // One that can no longer be chosen stays until another takes its place, as its notice says.
            provider_id: picked?.provider_id ?? (model === kept ? saved.provider_id : null),
            model: picked?.model ?? (model === kept ? saved.model : null),
          },
        }),
      );
    },
    onSuccess: (data) => {
      qc.setQueryData(["guidance", instance?.id, topic], data);
      onDone();
    },
  });
  const models = (choice?.models ?? []).map((m) => ({
    value: modelKey(m),
    label: m.model,
    note: m.provider_label,
  }));
  if (saved.model && !models.some((m) => m.value === kept))
    models.unshift({ value: kept, label: saved.model, note: "" });
  const known = [
    ...saved.files,
    ...(listed.data?.files ?? []).filter((f) => !saved.files.some((s) => s.id === f.id)),
  ];
  const all = tools.data?.tools ?? [];
  const gone = off.filter((name) => !all.some((x) => x.name === name));
  const tooLong = words.length > MOST_WORDS;
  return (
    <>
      <Note>{t("wordsAbout")}</Note>
      <Field label={t("words")} value={words} onChangeText={setWords} multiline placeholder={t("example")} />
      {tooLong && <Notice tone="danger">{t("tooLong", { count: words.length })}</Notice>}
      <Pick
        label={t("model")}
        options={[{ value: USUAL, label: t("modelUsual") }, ...models]}
        chosen={[model]}
        onChange={([value]) => setModel(value ?? USUAL)}
      />
      {saved.model_problem && model === kept && (
        <Notice tone="warn">{t("modelOff", { model: saved.model ?? "" })}</Notice>
      )}
      <Pick
        many
        label={t("files")}
        options={known.map((f) => ({
          value: f.id,
          label: f.name,
          disabled: files.length >= MOST_FILES && !files.includes(f.id),
        }))}
        chosen={files}
        onChange={setFiles}
      />
      <Pick
        many
        label={t("tools")}
        options={[
          ...all.map((x) => ({ value: x.name, label: toolName(x.name, x.title) })),
          ...gone.map((name) => ({ value: name, label: toolName(name, name) })),
        ]}
        chosen={off}
        onChange={setOff}
      />
      <Note>{t("toolsAbout")}</Note>
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      <Button label={t("save")} busy={save.isPending} disabled={tooLong} onPress={() => save.mutate()} />
    </>
  );
}

const styles = StyleSheet.create({ fields: { gap: 12, paddingBottom: 12 } });
