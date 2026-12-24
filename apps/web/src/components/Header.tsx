"use client";

import { ActionIcon, Menu, SegmentedControl, Tooltip, useMantineColorScheme } from "@mantine/core";
import { IconCheck, IconDeviceDesktop, IconLogout, IconMoon, IconSun } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useLogout, useMe, useUpdateMe } from "@/lib/api";
import { initials, showsInitials } from "@/lib/avatars";
import { useCssSize } from "@/lib/cssSize";
import { menuFor } from "@/lib/menu";
import { useUi } from "@/lib/store";
import { chooseWorkspace } from "@/lib/workspaces";
import { Avatar } from "./Avatar";
import { Inbox } from "./Inbox";
import { Search } from "./Search";
import { WorkspaceIcon, useCurrentWorkspace, useWorkspaceLabel } from "./WorkspaceIcon";

/**
 * The few things always at hand: search, notifications, and the menu of the avatar. That menu holds
 * every place of the app, like the menu around the sphere, for those who did not find that one.
 */
export function Header() {
  const t = useTranslations();
  const { data: me } = useMe();
  const openPanel = useUi((s) => s.openPanel);
  const logout = useLogout();
  const avatarOpen = useUi((s) => s.avatarOpen);
  const setAvatarOpen = useUi((s) => s.setAvatarOpen);
  const current = useCurrentWorkspace();
  const label = useWorkspaceLabel();
  // On a phone, what the sphere says stops before them while an answer is read (run/RunSpeech.tsx).
  const actions = useCssSize("--header-actions", "offsetWidth");
  if (!me) return null;
  const places = menuFor(me.role);
  const account = t("account.menu", { name: me.user.display_name });
  // The name of a button holds the text it shows (WCAG 2.5.3): somebody who speaks to their computer
  // says what they read, and without a picture they read initials. After a comma, a pause when it is
  // read aloud, and not in brackets: axe leaves out what is in brackets when it compares the two.
  // The tooltip keeps the sentence alone.
  const accountName = showsInitials(me.user.avatar)
    ? `${account}, ${initials(me.user.display_name)}`
    : account;

  return (
    // The bar spans the width but only its contents take clicks: the orbital menu can reach under it.
    <header className="pointer-events-none fixed inset-x-0 top-0 z-10 flex items-center justify-end px-[max(32px,var(--safe-side))] pt-[var(--bar-top)] max-sm:px-4 low:px-[max(16px,var(--safe-side))]">
      <div ref={actions} className="pointer-events-auto flex items-center gap-2">
        <Search />
        <Inbox />
        <Menu
          opened={avatarOpen}
          onChange={setAvatarOpen}
          position="bottom-end"
          width={264}
          radius="lg"
          shadow="md"
          offset={10}
          // Fixed like the bar: while it is placed, a menu that starts past the right edge would
          // widen a phone's page, and the bar with this button would slide out of view.
          floatingStrategy="fixed"
        >
          <Tooltip label={account} disabled={avatarOpen}>
            <Menu.Target>
              <ActionIcon
                variant="default"
                size={40}
                radius="xl"
                aria-label={accountName}
                data-guide="avatar"
                className="overflow-hidden"
              >
                <Avatar name={me.user.display_name} avatar={me.user.avatar} size={38} />
              </ActionIcon>
            </Menu.Target>
          </Tooltip>
          <Menu.Dropdown p={6} className="max-h-[calc(100dvh-96px)] overflow-y-auto">
            <div className="flex items-center gap-3 px-3 pb-2 pt-1.5">
              <Avatar name={me.user.display_name} avatar={me.user.avatar} size={36} />
              <div className="min-w-0">
                <div className="truncate text-sm font-semibold">{me.user.display_name}</div>
                <div className="truncate text-xs text-muted">{me.user.email}</div>
              </div>
            </div>
            <Menu.Divider />
            {/* The switcher: only when there is more than one workspace to open. */}
            {me.workspaces.length > 1 && (
              <>
                <Menu.Label>{t("workspaces.switch")}</Menu.Label>
                {me.workspaces.map((w) => (
                  <Menu.Item
                    key={w.id}
                    // Choosing one changes what Files shows: the screenshot tour leaves it alone.
                    data-tour="skip"
                    leftSection={<WorkspaceIcon workspace={w} size={20} />}
                    rightSection={
                      w.id === current?.id ? (
                        <IconCheck size={15} className="text-accent" aria-label={t("workspaces.open")} />
                      ) : null
                    }
                    aria-current={w.id === current?.id ? "true" : undefined}
                    onClick={() => chooseWorkspace(w.id)}
                  >
                    <span className="block truncate">{label(w)}</span>
                  </Menu.Item>
                ))}
                <Menu.Divider />
              </>
            )}
            {places.map(({ id, icon: Icon }) => (
              <div key={id}>
                {id === "account" && <Menu.Divider />}
                <Menu.Item
                  leftSection={<Icon size={17} stroke={1.6} className="text-muted" aria-hidden="true" />}
                  onClick={() => openPanel(id)}
                >
                  {t(`menu.items.${id}.label`)}
                </Menu.Item>
              </div>
            ))}
            <Menu.Divider />
            <ThemeSwitch />
            <Menu.Divider />
            {/* Never opened by the screenshot tour (apps/web/screenshots/record.ts). */}
            <Menu.Item
              color="red"
              data-tour="skip"
              leftSection={<IconLogout size={17} stroke={1.6} aria-hidden="true" />}
              onClick={() => logout.mutate()}
            >
              {t("settings.logout")}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>
    </header>
  );
}

const THEMES = [
  { value: "light", icon: IconSun },
  { value: "dark", icon: IconMoon },
  { value: "system", icon: IconDeviceDesktop },
] as const;

/** Light, dark, or as the device: three icons in a row, applied at once. */
function ThemeSwitch() {
  const t = useTranslations("settings");
  const { data: me } = useMe();
  const update = useUpdateMe();
  const { setColorScheme } = useMantineColorScheme();
  return (
    <div className="flex items-center justify-between gap-3 px-3 py-1.5">
      <span className="text-sm">{t("theme")}</span>
      <SegmentedControl
        size="xs"
        radius="xl"
        aria-label={t("theme")}
        // A setting, not a screen: the screenshot tour leaves it alone.
        data-tour="skip"
        value={me?.user.theme ?? "system"}
        onChange={(v) => {
          setColorScheme(v === "system" ? "auto" : (v as "light" | "dark"));
          update.mutate({ theme: v });
        }}
        data={THEMES.map(({ value, icon: Icon }) => ({
          value,
          label: (
            <Tooltip label={t(`themes.${value}`)}>
              <span className="grid h-5 w-6 place-items-center">
                <Icon size={15} stroke={1.7} aria-hidden="true" />
                <span className="sr-only">{t(`themes.${value}`)}</span>
              </span>
            </Tooltip>
          ),
        }))}
      />
    </div>
  );
}
