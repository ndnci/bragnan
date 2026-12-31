/**
 * Where to move or copy a file or a folder (ADR-0276), as the window of the web: a folder of the same space, then what to do
 * with a name that is already there.
 */
import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { folderPaths } from "@bragnan/client/folders";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Note, Notice } from "@/ui/kit";
import { PickList } from "@/ui/Pick";
import { Sheet } from "@/ui/Sheet";
import { SkeletonRows } from "@/ui/Skeleton";

export type Going = { how: "move" | "copy"; id: string; name: string; folder: boolean };
const ROOT = "root";
const WHEN = ["keep_both", "replace", "skip"] as const;

/** The folders that are not `id` nor inside it: nothing goes into itself. */
const outside = (id: string, folders: Schemas["Folder"][]) => {
  const inside = new Set([id]);
  for (let size = 0; size !== inside.size;) {
    size = inside.size;
    for (const f of folders) if (f.parent_id && inside.has(f.parent_id)) inside.add(f.id);
  }
  return folders.filter((f) => !inside.has(f.id));
};

export function FilesTo({
  going,
  onClose,
  onDone,
}: {
  going: Going | undefined;
  onClose: () => void;
  onDone: (said: string) => void;
}) {
  const t = useTranslations("shared.files.explorer");
  const tc = useTranslations("common");
  return (
    <Sheet
      open={!!going}
      title={going ? t(going.how === "move" ? "moveTitle" : "copyTitle", { count: 1 }) : ""}
      close={tc("cancel")}
      onClose={onClose}
    >
      {going && <Where key={`${going.how}${going.id}`} going={going} onDone={onDone} />}
    </Sheet>
  );
}

function Where({ going, onDone }: { going: Going; onDone: (said: string) => void }) {
  const t = useTranslations("shared.files.explorer");
  const root = useTranslations("files")("root");
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const [to, setTo] = useState<string>();
  const folders = useQuery({
    queryKey: ["files", instance?.id, "folders"],
    queryFn: () => unwrap(api.GET("/api/v1/folders", { params: { query: {} } })),
  });
  const send = useMutation({
    mutationFn: ({ folder, when }: { folder: string; when?: (typeof WHEN)[number] }) =>
      unwrap(
        api.POST("/api/v1/files/arrange", {
          body: {
            action: going.how,
            files: going.folder ? [] : [going.id],
            folders: going.folder ? [going.id] : [],
            folder_id: folder === ROOT ? null : folder,
            when_taken: when,
          },
        }),
      ),
    onSuccess: (now) => {
      if (now.taken.length > 0) return;
      onDone(
        now.failed.length > 0
          ? t("notCopied", { names: now.failed.join(", ") })
          : t(going.how === "move" ? "moved" : "copied", { count: now.done }),
      );
    },
  });
  const wrong = folders.error ?? send.error;
  if (to && send.data && send.data.taken.length > 0)
    return (
      <>
        <Note>{t("taken.what", { count: send.data.taken.length })}</Note>
        <Note>{send.data.taken.map((n) => n.name).join(", ")}</Note>
        <PickList
          options={WHEN.map((when) => ({
            value: when,
            label: t(`taken.${when}`),
            note: t(`taken.about.${when}`),
          }))}
          chosen={[]}
          onPick={(when) => send.mutate({ folder: to, when: WHEN.find((w) => w === when) })}
        />
        {wrong && <Notice tone="danger">{failure(wrong)}</Notice>}
      </>
    );
  return (
    <>
      <Note>{going.name}</Note>
      {wrong && <Notice tone="danger">{failure(wrong)}</Notice>}
      {folders.isLoading && <SkeletonRows />}
      {folders.data && (
        <PickList
          options={[
            { value: ROOT, label: root },
            ...folderPaths(going.folder ? outside(going.id, folders.data) : folders.data),
          ]}
          chosen={to ? [to] : []}
          onPick={(folder) => {
            setTo(folder);
            send.mutate({ folder });
          }}
        />
      )}
    </>
  );
}
