/** The folder of Files where an import makes its own: `Imports`, one of the person's, or a new one. */
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { importFolders } from "@bragnan/client/imports";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Button, Card, Field, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";

export function FolderChoice({
  value,
  onChange,
}: {
  value: string | null;
  onChange: (id: string | null) => void;
}) {
  const t = useTranslations("shared.imports.folder");
  const api = useApi();
  const { instance } = useApp();
  const qc = useQueryClient();
  const failure = useFailure();
  /** The name of a new one, while it is written. */
  const [name, setName] = useState<string>();
  const key = ["folders", instance?.id];
  const folders = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/folders")) });
  const create = useMutation({
    mutationFn: (called: string) => unwrap(api.POST("/api/v1/folders", { body: { name: called } })),
    onSuccess: async (folder) => {
      await qc.invalidateQueries({ queryKey: key });
      onChange(folder.id);
      setName(undefined);
    },
  });
  return (
    <Card>
      <Label>{t("label")}</Label>
      <Note>{t("hint")}</Note>
      <Pick
        label={t("label")}
        options={[{ value: "", label: "Imports" }, ...importFolders(folders.data ?? [])]}
        chosen={[value ?? ""]}
        onChange={([id]) => onChange(id || null)}
      />
      {name === undefined ? (
        <Button small kind="plain" label={t("newFolder")} onPress={() => setName("")} />
      ) : (
        <>
          <Field label={t("folderName")} value={name} onChangeText={setName} autoFocus />
          <Button
            small
            label={t("create")}
            busy={create.isPending}
            disabled={!name.trim()}
            onPress={() => create.mutate(name.trim())}
          />
        </>
      )}
      {create.error && <Notice tone="danger">{failure(create.error)}</Notice>}
    </Card>
  );
}
