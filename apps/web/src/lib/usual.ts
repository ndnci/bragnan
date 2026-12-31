"use client";

import { usualOptions, type RequestOptions } from "@bragnan/client/requestLimits";
import { useMemo } from "react";
import { choicePlace } from "@/components/composer/ModelPicker";
import { useCurrentWorkspace } from "@/components/WorkspaceIcon";
import { useCan, useOffered } from "./access";
import { useMe, useModelChoice } from "./api";
import { useSavePreferences } from "./preferences";

/** What every new request is given unless they choose otherwise for it (ADR-0269). */
export function useUsual(): [RequestOptions, ReturnType<typeof useSavePreferences>] {
  const kept = useMe().data?.user.preferences;
  const research = useCan("deep_research");
  const check = useOffered("self_check");
  const acceptAll = useOffered("accept_all");
  const fast = useOffered("fast");
  const thinking = useModelChoice(choicePlace(useCurrentWorkspace())).data?.thinking?.allowed !== false;
  const usual = useMemo(
    () => usualOptions(kept, { thinking, research, check, acceptAll, fast }),
    [kept, thinking, research, check, acceptAll, fast],
  );
  return [usual, useSavePreferences()];
}
