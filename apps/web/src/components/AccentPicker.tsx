"use client";

import { Button, ColorSwatch, Radio, Tooltip, useComputedColorScheme } from "@mantine/core";
import { IconCheck } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { ACCENTS, accentOn, type Accent } from "@bragnan/client/accents";
import { OF_THE_INSTANCE } from "@/lib/layouts";

/**
 * The colours of the interface (ADR-0258), to choose one: for the person, or for everyone here who chose none
 * (Administration). Each has its name: a colour alone says nothing to who does not see it.
 */
export function AccentPicker({
  accent,
  chosen,
  instance,
  choose,
}: {
  /** The one on screen. */
  accent: Accent;
  chosen: string;
  /** What those who choose nothing have; left out where that is what is chosen. */
  instance?: Accent;
  choose: (id: string) => void;
}) {
  const t = useTranslations("settings.accent");
  const theme = useComputedColorScheme("dark");
  const follows = instance && (!chosen || chosen === OF_THE_INSTANCE);
  return (
    <div data-testid="accent-picker">
      <Radio.Group value={accent.id} onChange={choose} aria-label={t("label")}>
        <div className="flex flex-wrap gap-1.5">
          {ACCENTS.map((a) => {
            const on = a.id === accent.id;
            return (
              <Tooltip key={a.id} label={t(`names.${a.id}`)} withArrow>
                <Radio.Card
                  value={a.id}
                  aria-label={t(`names.${a.id}`)}
                  data-accent={a.id}
                  withBorder={false}
                  className="grid size-10 place-items-center rounded-full bg-transparent"
                  style={{ width: 40, boxShadow: on ? `inset 0 0 0 2px ${accentOn(a, theme)}` : undefined }}
                >
                  <ColorSwatch component="span" color={accentOn(a, theme)} size={28} withShadow={false}>
                    {on && (
                      <IconCheck
                        size={16}
                        stroke={3}
                        color={theme === "dark" ? "#0b0d13" : "#fff"}
                        aria-hidden
                      />
                    )}
                  </ColorSwatch>
                </Radio.Card>
              </Tooltip>
            );
          })}
        </div>
      </Radio.Group>
      <p className="m-0 mt-1 flex min-h-7 flex-wrap items-center gap-x-2 text-[13px]" aria-live="polite">
        <span className="font-medium">{t(`names.${accent.id}`)}</span>
        {follows && <span className="text-xs text-muted">{t("ofInstance")}</span>}
        {instance && !follows && (
          <Button size="compact-xs" variant="subtle" onClick={() => choose(OF_THE_INSTANCE)}>
            {t("follow", { name: t(`names.${instance.id}`) })}
          </Button>
        )}
      </p>
    </div>
  );
}
