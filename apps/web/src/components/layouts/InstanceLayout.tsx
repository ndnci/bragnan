"use client";

import { useSaveInstanceSetting } from "@/lib/api";
import { layoutOf, type OwnLayout } from "@/lib/layouts";
import type { OptionEditorProps } from "@/lib/optionEditors";
import { useNotify } from "../panels/ui";
import LayoutsWindow from "./LayoutsWindow";

/** Theirs are not kept in a list: the one they make is the one of the instance. */
const NO_LAYOUTS: OwnLayout[] = [];

/** Administration → Instance: what the home screen of those who choose nothing looks like (ADR-0156). */
export default function InstanceLayout({ setting, opened, onSaved, onClose }: OptionEditorProps) {
  const save = useSaveInstanceSetting();
  const notify = useNotify();
  const layout = layoutOf(setting.fields[0]?.value ?? undefined, undefined);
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
    <LayoutsWindow
      opened={opened}
      screen="wide"
      onClose={onClose}
      everyone={{ layout, chosen: layout.id, instance: layout, choose, own: NO_LAYOUTS }}
    />
  );
}
