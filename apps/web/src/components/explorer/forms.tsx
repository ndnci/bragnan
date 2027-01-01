"use client";

import { TextInput } from "@mantine/core";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { fileKeys, uploadFile, useCreateFolder } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { SubmitButton } from "../Explain";
import { FormActions } from "../FormModal";
import { useNotify } from "../panels/ui";

export function NewFolder({
  folder,
  workspace,
  onDone,
  onMade,
}: {
  folder?: string;
  workspace?: string;
  onDone: () => void;
  onMade?: (id: string) => void;
}) {
  const t = useTranslations("files");
  const notify = useNotify();
  const create = useCreateFolder();
  const [name, setName] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("newFolder")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!name.trim()) return;
        create.mutate(
          { name: name.trim(), parent_id: folder ?? null, workspace_id: workspace ?? null },
          {
            onSuccess: (made) => {
              notify.saved();
              onMade?.(made.id);
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("folderName")}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** An empty text file, open to be written at once. Its name says how it is edited. */
export function NewFile({
  folder,
  workspace,
  onCancel,
  onMade,
}: {
  folder?: string;
  workspace?: string;
  onCancel: () => void;
  onMade: (id: string) => void;
}) {
  const t = useTranslations("files");
  const tc = useTranslations();
  const notify = useNotify();
  const qc = useQueryClient();
  const [name, setName] = useState("");
  const create = useMutation({
    mutationFn: () => {
      const typed = name.trim();
      return uploadFile(new Blob([]), {
        // A name without an extension is a note.
        name: typed.includes(".") ? typed : `${typed}.txt`,
        folder_id: folder,
        workspace_id: workspace,
      });
    },
    onSuccess: async (file) => {
      await qc.invalidateQueries({ queryKey: fileKeys.all });
      onMade(file.id);
    },
    onError: (e) => {
      if (!fieldErrors(e, tc).name) notify.error(e);
    },
  });
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("editor.newFile")}
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) create.mutate();
      }}
    >
      <TextInput
        data-autofocus
        label={t("fields.name")}
        description={t("editor.nameHint")}
        placeholder="notes.md"
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={fieldErrors(create.error, tc).name}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton disabled={!name.trim()} loading={create.isPending}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
