"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconAlertTriangle, IconCpu, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useClearModelChoice } from "@/lib/api";
import type { Active } from "@bragnan/client/modelChoice";
import { useUi } from "@/lib/store";
import { useNotify } from "../panels/ui";

/**
 * The model chosen for the next message or for every message, near the composer (ADR-0076):
 * its name, what it is for, and × to go back to the settings.
 */
export function ModelChip({ active }: { active: NonNullable<Active> }) {
  const t = useTranslations("modelChoice");
  const notify = useNotify();
  const setNext = useUi((s) => s.setNextModel);
  const setPicker = useUi((s) => s.setModelPicker);
  const clear = useClearModelChoice();
  const refused = active.kind === "kept" ? active.refused : null;
  const hereOnly = active.kind === "kept" && active.hereOnly;
  const about =
    active.kind === "next"
      ? t("chip.next")
      : refused
        ? t(hereOnly ? "chip.notHere" : "chip.refused")
        : t("chip.kept");
  const reset = () => {
    if (active.kind === "next") {
      setNext(null);
      return;
    }
    clear.mutate(undefined, { onSuccess: () => notify.saved(t("resetDone")), onError: notify.error });
  };
  const warn = refused !== null && !hereOnly;
  return (
    <span
      data-testid="model-chip"
      className={`inline-flex max-w-full items-center gap-1 rounded-full border py-0.5 ps-2.5 pe-1 text-xs ${
        warn ? "border-warn text-warn" : refused ? "border-line text-muted" : "border-accent text-accent"
      }`}
    >
      <Tooltip label={about} multiline maw={260} events={{ hover: true, focus: true, touch: true }}>
        <button
          type="button"
          className="inline-flex min-w-0 cursor-pointer items-center gap-1 border-0 bg-transparent p-0 text-inherit"
          aria-label={t("chip.label", { model: active.model, about })}
          onClick={() => setPicker(true)}
        >
          {warn ? (
            <IconAlertTriangle size={14} aria-hidden="true" />
          ) : (
            <IconCpu size={14} aria-hidden="true" />
          )}
          <span className={`truncate ${refused ? "line-through" : ""}`}>{active.model}</span>
        </button>
      </Tooltip>
      <Tooltip label={t("useSettings")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={20}
          radius="xl"
          aria-label={t("useSettings")}
          loading={clear.isPending}
          onClick={reset}
        >
          <IconX size={12} />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}
