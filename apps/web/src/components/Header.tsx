"use client";

import { ActionIcon, Tooltip, useComputedColorScheme, useMantineColorScheme } from "@mantine/core";
import { IconHelp, IconMoon, IconSun } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMe, useUpdateMe } from "@/lib/api";
import { useUi } from "@/lib/store";
import { Brand } from "./BrandMark";
import { Inbox } from "./Inbox";
import { Search } from "./Search";

export function Header() {
  const t = useTranslations();
  const { data: me } = useMe();
  const { setColorScheme } = useMantineColorScheme();
  const scheme = useComputedColorScheme("dark");
  const update = useUpdateMe();
  const openPanel = useUi((s) => s.openPanel);
  const setGuideStep = useUi((s) => s.setGuideStep);
  const next = scheme === "dark" ? "light" : "dark";
  const initial = (me?.user.display_name ?? "?").trim().charAt(0).toUpperCase();

  return (
    // The bar spans the width but only its contents take clicks: the orbital menu can reach under it.
    <header className="pointer-events-none fixed inset-x-0 top-0 z-10 flex items-center justify-between px-8 py-6 max-sm:px-4 max-sm:py-4">
      <div className="pointer-events-auto">
        <Brand />
      </div>
      <div className="pointer-events-auto flex items-center gap-2">
        {me && <Search />}
        {me && <Inbox />}
        <Tooltip label={t("settings.replayGuide")}>
          <ActionIcon
            variant="default"
            size={40}
            radius={13}
            aria-label={t("settings.replayGuide")}
            onClick={() => setGuideStep(0)}
          >
            <IconHelp size={20} stroke={1.6} />
          </ActionIcon>
        </Tooltip>
        <Tooltip label={t(`settings.themes.${next}`)}>
          <ActionIcon
            variant="default"
            size={40}
            radius={13}
            aria-label={`${t("settings.theme")}: ${t(`settings.themes.${next}`)}`}
            onClick={() => {
              setColorScheme(next);
              if (me) update.mutate({ theme: next });
            }}
          >
            {scheme === "dark" ? <IconSun size={20} stroke={1.6} /> : <IconMoon size={20} stroke={1.6} />}
          </ActionIcon>
        </Tooltip>
        <ActionIcon
          variant="default"
          size={40}
          radius="xl"
          aria-label={t("menu.items.settings.label")}
          onClick={() => openPanel("settings")}
          className="font-semibold"
          c="var(--accent)"
        >
          {initial}
        </ActionIcon>
      </div>
    </header>
  );
}
