"use client";

import { Alert, SegmentedControl } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { type AutonomyMode, MODES } from "@/lib/autonomy";

/** One of the three modes (ADR-0097), and what the chosen one means before it is applied. */
export function ModePicker({
  value,
  onChange,
  stacked,
  opensFeatures,
  busy,
}: {
  /** None: the settings are not those of a mode, and nothing is chosen yet. */
  value: AutonomyMode | null;
  onChange: (mode: AutonomyMode) => void;
  /** One mode under the other, where there is no room for three side by side. */
  stacked?: boolean;
  /** Whether the mode also opens features of the code sandbox here. */
  opensFeatures: boolean;
  /** A choice is being saved. */
  busy?: boolean;
}) {
  const t = useTranslations("autonomy");
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  return (
    <div className="flex flex-col gap-2" data-testid="mode-picker">
      <SegmentedControl
        fullWidth
        aria-label={t("mode")}
        orientation={stacked || narrow ? "vertical" : "horizontal"}
        value={value ?? ""}
        disabled={busy}
        onChange={(v) => onChange(v as AutonomyMode)}
        data={MODES.map((m) => ({ value: m, label: t(`modes.${m}.name`) }))}
      />
      {value && (
        <div className="flex flex-col gap-2 text-xs text-muted" role="status">
          <p className="m-0">{t(`modes.${value}.about`)}</p>
          {value !== "careful" && (
            <>
              <p className="m-0">{t("keeps")}</p>
              {opensFeatures && <p className="m-0">{t("opens")}</p>}
              <Alert
                color="yellow"
                variant="light"
                p="xs"
                icon={<IconAlertTriangle size={16} aria-hidden="true" />}
              >
                <span className="text-xs">{t(`modes.${value}.warning`)}</span>
              </Alert>
            </>
          )}
        </div>
      )}
    </div>
  );
}
