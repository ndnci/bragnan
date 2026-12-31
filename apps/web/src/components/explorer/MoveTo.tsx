"use client";

import { Button } from "@mantine/core";
import { IconFolder, IconFolders } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { folderPaths } from "@bragnan/client/folders";
import { useFolders, useMe } from "@/lib/api";
import { FormActions, FormModal } from "../FormModal";
import { Select } from "../Select";
import { useWorkspaceLabel, WorkspaceIcon } from "../WorkspaceIcon";
import { insideOne, type Item } from "./logic";
import type { Target } from "./useArranging";

type Going = { how: "move" | "copy"; items: Item[] };

/** Where to move or copy what is chosen, for who does not drag it: a space when there are several, and a folder. */
export function MoveTo({
  going,
  workspace,
  onClose,
  onGo,
}: {
  going: Going | null;
  workspace?: string;
  onClose: () => void;
  onGo: (how: Going["how"], items: Item[], to: Target) => void;
}) {
  const t = useTranslations("files.explorer");
  return (
    <FormModal
      opened={going !== null}
      onClose={onClose}
      title={going && t(going.how === "move" ? "moveTitle" : "copyTitle", { count: going.items.length })}
      size="md"
    >
      {going && (
        <Choice
          going={going}
          workspace={workspace}
          onClose={onClose}
          onGo={(to) => onGo(going.how, going.items, to)}
        />
      )}
    </FormModal>
  );
}

const ROOT = "root";

function Choice({
  going,
  workspace,
  onClose,
  onGo,
}: {
  going: Going;
  workspace?: string;
  onClose: () => void;
  onGo: (to: Target) => void;
}) {
  const t = useTranslations("files");
  const te = useTranslations("files.explorer");
  const { data: me } = useMe();
  const label = useWorkspaceLabel();
  const spaces = me?.workspaces ?? [];
  const [space, setSpace] = useState(workspace ?? spaces[0]?.id);
  const [folder, setFolder] = useState<string>(ROOT);
  const folders = useFolders(space);
  const moved = new Set(going.items.flatMap((i) => (i.folder ? [i.id] : [])));
  const possible = (folders.data ?? []).filter((d) => !insideOne(d.id, moved, folders.data ?? []));
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        onGo({ folder: folder === ROOT ? undefined : folder, workspace: space });
      }}
    >
      {spaces.length > 1 && (
        <Select
          label={te("space")}
          description={space === workspace ? undefined : te("otherSpace")}
          allowDeselect={false}
          value={space ?? null}
          onChange={(v) => {
            setSpace(v ?? undefined);
            setFolder(ROOT);
          }}
          data={spaces.map((w) => ({
            value: w.id,
            label: label(w),
            icon: <WorkspaceIcon workspace={w} size={16} />,
          }))}
        />
      )}
      <Select
        data-autofocus
        label={t("fields.folder")}
        allowDeselect={false}
        value={folder}
        onChange={(v) => setFolder(v ?? ROOT)}
        data={[
          { value: ROOT, label: t("root"), icon: <IconFolders size={16} aria-hidden="true" /> },
          ...folderPaths(possible).map((d) => ({ ...d, icon: <IconFolder size={16} aria-hidden="true" /> })),
        ]}
      />
      <FormActions onCancel={onClose}>
        <Button type="submit">{te(going.how === "move" ? "moveHere" : "copyHere")}</Button>
      </FormActions>
    </form>
  );
}
