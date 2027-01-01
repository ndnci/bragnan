"use client";

import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";
import { ChooseFolder } from "../../files/ChooseFile";

/** The folder of Files where an import makes its own. Null: `Imports`, as it always was. */
export function FolderChoice({
  value,
  onChange,
}: {
  value: string | null;
  onChange: (id: string | null) => void;
}) {
  const t = useTranslations("agentImports.folder");
  const { data: me } = useMe();
  return (
    <ChooseFolder
      className="max-w-md"
      label={t("label")}
      description={t("hint")}
      usual={`Imports · ${t("usual")}`}
      // What is imported belongs to the person, whatever space is open.
      workspace={me?.workspaces.find((w) => w.kind === "personal")?.id}
      value={value}
      onChange={onChange}
    />
  );
}
