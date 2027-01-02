/** What Bragnan follows in a topic, or in a shared space (ADR-0257): read there, and changed. */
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
import { ChooseFiles } from "./files/Choose";
import { Button, Field, Note, Notice } from "./kit";
import { Pick } from "./Pick";
import { Sheet } from "./Sheet";
import { SkeletonRows } from "./Skeleton";
import { useToolName } from "./toolName";

type Guidance = Schemas["GuidanceView"];

/** The value of the list that leaves the model of every other topic. */
const USUAL = "";

/** Where instructions are followed. */
export interface GuidancePlace {
  kind: "topic" | "space";
  id: string;
}

export function useGuidance({ kind, id }: GuidancePlace) {
  const api = useApi();
  const { instance } = useApp();
  const params = { params: { path: { id } } };
  return useQuery({
    queryKey: ["guidance", instance?.id, id],
    queryFn: () =>
      unwrap(
        kind === "space"
          ? api.GET("/api/v1/workspaces/{id}/guidance", params)
          : api.GET("/api/v1/memory/contexts/{id}/guidance", params),
      ),
  });
}

export function Instructions({
  place,
  title,
  open,
  onClose,
}: {
  place: GuidancePlace;
  title: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("shared.guidance");
  const tc = useTranslations("common");
  const failure = useFailure();
  const guidance = useGuidance(place);
  return (
    <Sheet open={open} title={t("editWho", { name: title })} close={tc("cancel")} onClose={onClose}>
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={styles.fields}>
        {guidance.data ? (
          <Fields
            key={guidance.data.updated_at ?? "new"}
            place={place}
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

function Fields({
  place: { kind, id },
  saved,
  onDone,
}: {
  place: GuidancePlace;
  saved: Guidance;
  onDone: () => void;
}) {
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
  const [files, setFiles] = useState(saved.files.map(({ id, name }) => ({ id, name })));
  const [off, setOff] = useState(saved.tools_off);
  const tools = useQuery({
    queryKey: ["tools", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/tools")),
  });
  const save = useMutation({
    mutationFn: () => {
      const picked = choice?.models.find((m) => modelKey(m) === model);
      const given = {
        params: { path: { id } },
        body: {
          words,
          files: files.map((f) => f.id),
          tools_off: off,
          // One that can no longer be chosen stays until another takes its place, as its notice says.
          provider_id: picked?.provider_id ?? (model === kept ? saved.provider_id : null),
          model: picked?.model ?? (model === kept ? saved.model : null),
        },
      };
      return unwrap(
        kind === "space"
          ? api.PUT("/api/v1/workspaces/{id}/guidance", given)
          : api.PUT("/api/v1/memory/contexts/{id}/guidance", given),
      );
    },
    onSuccess: (data) => {
      qc.setQueryData(["guidance", instance?.id, id], data);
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
  const all = tools.data?.tools ?? [];
  const gone = off.filter((name) => !all.some((x) => x.name === name));
  const space = kind === "space";
  const tooLong = words.length > MOST_WORDS;
  return (
    <>
      <Note>{t(space ? "wordsAboutSpace" : "wordsAbout")}</Note>
      <Field
        label={t("words")}
        value={words}
        onChangeText={setWords}
        multiline
        placeholder={t(space ? "exampleSpace" : "example")}
      />
      {tooLong && <Notice tone="danger">{t("tooLong", { count: words.length })}</Notice>}
      {!space && (
        <Pick
          titled
          label={t("model")}
          options={[{ value: USUAL, label: t("modelUsual") }, ...models]}
          chosen={[model]}
          onChange={([value]) => setModel(value ?? USUAL)}
        />
      )}
      {saved.model_problem && model === kept && (
        <Notice tone="warn">{t("modelOff", { model: saved.model ?? "" })}</Notice>
      )}
      <ChooseFiles
        label={t("files")}
        most={MOST_FILES}
        space={space ? id : undefined}
        value={files}
        onChange={setFiles}
      />
      <Pick
        many
        titled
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
