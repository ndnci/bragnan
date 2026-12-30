"use client";

import { ColorSwatch, Radio, Tooltip, useComputedColorScheme } from "@mantine/core";
import { IconCheck, IconSlash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { ACCENTS, accentOn } from "@bragnan/client/accents";

/** What `Radio.Group` calls the choice of no colour: an empty value is no choice for it. */
const NONE = "none";

/** One of the ten colours of the interface (ADR-0258) for a page or a tile, or that of what is around it. */
export function ColourChoice({
  label,
  colour,
  onChange,
}: {
  label: string;
  colour: string | null;
  onChange: (colour: string | null) => void;
}) {
  const t = useTranslations("settings.accent.names");
  const tp = useTranslations("pages.form");
  const theme = useComputedColorScheme("dark");
  const ring = (on: boolean, shade: string) => ({
    width: 38,
    boxShadow: on ? `inset 0 0 0 2px ${shade}` : undefined,
  });
  const cell = "grid size-[38px] place-items-center rounded-full bg-transparent";
  return (
    <Radio.Group
      label={label}
      value={colour ?? NONE}
      onChange={(c) => onChange(c === NONE ? null : c)}
      labelProps={{ mb: 6 }}
    >
      <div className="flex flex-wrap gap-1">
        <Tooltip label={tp("noColour")} withArrow>
          <Radio.Card
            value={NONE}
            aria-label={tp("noColour")}
            withBorder={false}
            className={cell}
            style={ring(colour === null, "var(--accent)")}
          >
            <span className="grid size-[26px] place-items-center rounded-full border border-line text-muted">
              <IconSlash size={16} aria-hidden="true" />
            </span>
          </Radio.Card>
        </Tooltip>
        {ACCENTS.map((a) => {
          const on = a.id === colour;
          return (
            <Tooltip key={a.id} label={t(a.id)} withArrow>
              <Radio.Card
                value={a.id}
                aria-label={t(a.id)}
                withBorder={false}
                className={cell}
                style={ring(on, accentOn(a, theme))}
              >
                <ColorSwatch component="span" color={accentOn(a, theme)} size={26} withShadow={false}>
                  {on && (
                    <IconCheck
                      size={15}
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
  );
}
