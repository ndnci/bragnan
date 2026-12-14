"use client";

import { ActionIcon, Menu, Tooltip, useComputedColorScheme, useMantineColorScheme } from "@mantine/core";
import {
  IconHelp,
  IconLogout,
  IconMoon,
  IconServerCog,
  IconSettings,
  IconSun,
  IconUserCircle,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useLogout, useMe, useUpdateMe } from "@/lib/api";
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
  const logout = useLogout();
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
        {me && (
          <Tooltip label={t("menu.items.settings.label")}>
            <ActionIcon
              variant="default"
              size={40}
              radius={13}
              aria-label={t("menu.items.settings.label")}
              onClick={() => openPanel("settings")}
            >
              <IconSettings size={20} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        )}
        {me && (
          // Who is signed in, and what is about them (Your account) or about everyone (Administration).
          <Menu position="bottom-end" width={260} radius="md" shadow="md">
            <Menu.Target>
              <ActionIcon
                variant="default"
                size={40}
                radius="xl"
                aria-label={t("account.menu", { name: me.user.display_name })}
                className="font-semibold"
                c="var(--accent)"
              >
                {initial}
              </ActionIcon>
            </Menu.Target>
            <Menu.Dropdown>
              <div className="px-3 py-2">
                <div className="truncate text-sm font-semibold">{me.user.display_name}</div>
                <div className="truncate text-xs text-muted">{me.user.email}</div>
              </div>
              <Menu.Divider />
              <Menu.Item
                leftSection={<IconUserCircle size={16} aria-hidden="true" />}
                onClick={() => openPanel("account")}
              >
                {t("menu.items.account.label")}
              </Menu.Item>
              {me.user.is_instance_admin && (
                <Menu.Item
                  leftSection={<IconServerCog size={16} aria-hidden="true" />}
                  onClick={() => openPanel("admin")}
                >
                  {t("menu.items.admin.label")}
                </Menu.Item>
              )}
              <Menu.Divider />
              {/* Never opened by the screenshot tour (apps/web/screenshots/record.ts). */}
              <Menu.Item
                color="red"
                data-tour="skip"
                leftSection={<IconLogout size={16} aria-hidden="true" />}
                onClick={() => logout.mutate()}
              >
                {t("settings.logout")}
              </Menu.Item>
            </Menu.Dropdown>
          </Menu>
        )}
      </div>
    </header>
  );
}
