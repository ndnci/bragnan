import dynamic from "next/dynamic";
import type { ComponentType } from "react";
import type { InstanceSetting } from "./api";

export interface OptionEditorProps {
  setting: InstanceSetting;
  opened: boolean;
  onSaved?: () => void;
  onClose: () => void;
}

/**
 * The settings of the instance that are not changed in a form. What people choose for themselves somewhere else
 * is chosen for everyone with the same component, never with a poorer list (AGENTS.md, rule 9).
 */
export const OPTION_EDITORS: Partial<Record<string, ComponentType<OptionEditorProps>>> = {
  home_layout: dynamic(() => import("@/components/layouts/InstanceLayout")),
  instance_accent: dynamic(() => import("@/components/InstanceAccent")),
  dictation: dynamic(() => import("@/components/panels/voice/DictationEditor")),
};
