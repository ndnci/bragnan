/** The folder of Files where an import makes its own: `Imports`, one of the person's, or a new one. */
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { ChooseFolder } from "../files/Choose";
import { Card } from "../kit";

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
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return (
    <Card>
      <ChooseFolder
        label={t("label")}
        about={t("hint")}
        usual={`Imports · ${t("usual")}`}
        // What is imported belongs to the person, whatever space is open.
        space={me.data?.workspaces.find((w) => w.kind === "personal")?.id}
        value={value}
        onChange={onChange}
      />
    </Card>
  );
}
