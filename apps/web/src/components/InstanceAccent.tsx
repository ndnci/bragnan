"use client";

import { useTranslations } from "next-intl";
import { accentOf } from "@bragnan/client/accents";
import { useSaveInstanceSetting } from "@/lib/api";
import type { OptionEditorProps } from "@/lib/optionEditors";
import { AccentPicker } from "./AccentPicker";
import { FormModal } from "./FormModal";
import { useNotify } from "./panels/ui";

/** Administration → Instance: the colour of the interface for those who choose none (ADR-0258). */
export default function InstanceAccent({ setting, opened, onSaved, onClose }: OptionEditorProps) {
  const t = useTranslations("options.units.instance_accent");
  const save = useSaveInstanceSetting();
  const notify = useNotify();
  // The one just chosen, until the server says it.
  const accent = accentOf(
    (save.isPending ? save.variables.values.value : undefined) ?? setting.fields[0]?.value ?? undefined,
  );
  const choose = (value: string) =>
    save.mutate(
      { unit: setting.id, values: { value }, password: null },
      {
        onSuccess: () => {
          notify.saved();
          onSaved?.();
        },
        onError: notify.error,
      },
    );
  return (
    <FormModal opened={opened} onClose={onClose} title={t("name")} size="md">
      <p className="m-0 mb-3 text-xs text-muted">{t("about")}</p>
      <AccentPicker accent={accent} chosen={accent.id} choose={choose} />
    </FormModal>
  );
}
