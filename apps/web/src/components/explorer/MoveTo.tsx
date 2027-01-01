"use client";

import { useTranslations } from "next-intl";
import { ChooseWindow } from "../files/ChooseFile";
import type { Item } from "./logic";
import type { Target } from "./useArranging";

type Going = { how: "move" | "copy"; items: Item[] };

/** Where to move or copy what is chosen, for who does not drag it: a folder, in this space or in another one. */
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
  const copies = going?.how === "copy";
  return (
    <ChooseWindow
      what="folder"
      root
      opened={going !== null}
      onClose={onClose}
      title={going && t(copies ? "copyTitle" : "moveTitle", { count: going.items.length })}
      confirm={t(copies ? "copyHere" : "moveHere")}
      from={{ workspace }}
      elsewhere={t("otherSpace")}
      not={new Set(going?.items.flatMap((i) => (i.folder ? [i.id] : [])))}
      onFolder={(folder, space) => going && onGo(going.how, going.items, { folder, workspace: space })}
    />
  );
}
