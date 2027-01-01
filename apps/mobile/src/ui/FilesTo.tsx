/**
 * Where to move or copy a file or a folder (ADR-0276), as the window of the web: a folder, of this space or of
 * another one, then what to do with a name that is already there.
 */
import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi } from "@/state";
import { useFailure } from "@/ui/failure";
import { ChooseSheet } from "@/ui/files/Choose";
import { Note, Notice } from "@/ui/kit";
import { PickList } from "@/ui/Pick";
import { Sheet } from "@/ui/Sheet";
import { SkeletonRows } from "@/ui/Skeleton";

export type Going = { how: "move" | "copy"; id: string; name: string; folder: boolean };
type Place = { folder: string | null; space?: string };
const WHEN = ["keep_both", "replace", "skip"] as const;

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
  const failure = useFailure();
  const api = useApi();
  const [to, setTo] = useState<Place>();
  const send = useMutation({
    mutationFn: ({ place, when }: { place: Place; when?: (typeof WHEN)[number] }) =>
      unwrap(
        api.POST("/api/v1/files/arrange", {
          body: {
            action: going!.how,
            files: going!.folder ? [] : [going!.id],
            folders: going!.folder ? [going!.id] : [],
            folder_id: place.folder,
            workspace_id: place.space,
            when_taken: when,
          },
        }),
      ),
    onSuccess: (now) => {
      if (now.taken.length > 0) return;
      setTo(undefined);
      onDone(
        now.failed.length > 0
          ? t("notCopied", { names: now.failed.join(", ") })
          : t(going!.how === "move" ? "moved" : "copied", { count: now.done }),
      );
    },
  });
  const close = () => {
    setTo(undefined);
    send.reset();
    onClose();
  };
  const title = going ? t(going.how === "move" ? "moveTitle" : "copyTitle", { count: 1 }) : "";
  const taken = send.data?.taken ?? [];
  return (
    <>
      <ChooseSheet
        what="folder"
        root
        open={!!going && !to}
        title={title}
        not={going?.folder ? going.id : undefined}
        confirm={t(going?.how === "copy" ? "copyHere" : "moveHere")}
        onClose={close}
        onFolder={(folder, space) => {
          const place = { folder, space };
          setTo(place);
          send.mutate({ place });
        }}
      />
      <Sheet open={!!going && !!to} title={title} close={tc("cancel")} onClose={close}>
        {going && <Note>{going.name}</Note>}
        {send.isError && <Notice tone="danger">{failure(send.error)}</Notice>}
        {send.isPending && <SkeletonRows />}
        {to && taken.length > 0 && !send.isPending && (
          <>
            <Note>{t("taken.what", { count: taken.length })}</Note>
            <PickList
              options={WHEN.map((when) => ({
                value: when,
                label: t(`taken.${when}`),
                note: t(`taken.about.${when}`),
              }))}
              chosen={[]}
              onPick={(when) => send.mutate({ place: to, when: WHEN.find((w) => w === when) })}
            />
          </>
        )}
      </Sheet>
    </>
  );
}
