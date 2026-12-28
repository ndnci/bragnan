"use client";

import { TextInput } from "@mantine/core";
import { IconFolder, IconFolderPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { useCreateFolder, useFolders } from "@/lib/api";
import { importFolders } from "@/lib/importCards";
import { SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { useNotify } from "../ui";

/** The folder of Files where an import makes its own. Null: `Imports`, as it always was. */
export function FolderChoice({
  value,
  onChange,
}: {
  value: string | null;
  onChange: (id: string | null) => void;
}) {
  const t = useTranslations("agentImports.folder");
  const tf = useTranslations("files");
  const notify = useNotify();
  const folders = useFolders();
  const create = useCreateFolder();
  const [making, setMaking] = useState<string | null>(null);
  const icon = <IconFolder size={16} aria-hidden="true" />;
  const paths = useMemo(() => importFolders(folders.data ?? []), [folders.data]);
  return (
    <>
      <Select
        className="max-w-md"
        label={t("label")}
        description={t("hint")}
        value={value ?? ""}
        onChange={(v) => onChange(v || null)}
        allowDeselect={false}
        data={[
          { value: "", label: "Imports", hint: t("usual"), icon },
          ...paths.map((p) => ({ ...p, icon })),
        ]}
        actions={[
          {
            label: tf("newFolder"),
            icon: <IconFolderPlus size={16} aria-hidden="true" />,
            run: (name: string) => setMaking(name),
          },
        ]}
      />
      <FormModal opened={making !== null} onClose={() => setMaking(null)} title={tf("newFolder")} size="md">
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            const name = making?.trim();
            if (!name) return;
            create.mutate(
              { name, parent_id: null },
              {
                onSuccess: (folder) => {
                  onChange(folder.id);
                  setMaking(null);
                },
                onError: notify.error,
              },
            );
          }}
        >
          <TextInput
            data-autofocus
            label={tf("folderName")}
            value={making ?? ""}
            onChange={(e) => setMaking(e.currentTarget.value)}
          />
          <FormActions onCancel={() => setMaking(null)}>
            <SubmitButton disabled={!making?.trim()} loading={create.isPending}>
              {tf("create")}
            </SubmitButton>
          </FormActions>
        </form>
      </FormModal>
    </>
  );
}
