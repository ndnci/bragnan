"use client";

import { ActionIcon, Menu, Tooltip, UnstyledButton, useMantineColorScheme } from "@mantine/core";
import {
  IconCheck,
  IconCreditCard,
  IconDeviceDesktop,
  IconEye,
  IconEyeClosed,
  IconExternalLink,
  IconLayoutDashboard,
  IconLogout,
  IconMoon,
  IconPlanet,
  IconSun,
  IconUsersGroup,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useState, type ReactNode } from "react";
import { useOffered } from "@/lib/access";
import { useLogout, useMe, useUpdateMe } from "@/lib/api";
import { initials, showsInitials } from "@/lib/avatars";
import { useCssSize } from "@/lib/cssSize";
import { menuFor } from "@/lib/menu";
import { useFades } from "@/lib/fades";
import { useShortcuts, useSphere } from "@/lib/preferences";
import { inBar, toggled, workspaceRow } from "@/lib/shortcuts";
import { useUi } from "@/lib/store";
import { chooseWorkspace } from "@/lib/workspaces";
import { Avatar } from "./Avatar";
import { Explained } from "./Explain";
import { Inbox } from "./Inbox";
import { Search } from "./Search";
import { WakeButton } from "./wake/WakeButton";
import { WorkspaceIcon, useCurrentWorkspace, useWorkspaceLabel } from "./WorkspaceIcon";

/**
 * The few things always at hand: search, notifications, and the menu of the avatar. That menu holds
 * every place of the app, like the menu around the sphere, for those who did not find that one. The
 * eye of a row puts it in the bar too, between the search and the notifications.
 */
export function Header() {
  const t = useTranslations();
  const { data: me } = useMe();
  const openPanel = useUi((s) => s.openPanel);
  const openSettings = useUi((s) => s.openSettings);
  const logout = useLogout();
  const avatarOpen = useUi((s) => s.avatarOpen);
  const setAvatarOpen = useUi((s) => s.setAvatarOpen);
  const current = useCurrentWorkspace();
  const [sphere] = useSphere();
  const label = useWorkspaceLabel();
  const pages = useOffered("pages");
  const onPages = useUi((s) => !!s.home.pages);
  const turn = useUi((s) => s.turn);
  // On a phone, what the sphere says stops before them while an answer is read (run/RunSpeech.tsx).
  const actions = useCssSize("--header-actions", "offsetWidth");
  if (!me) return null;
  const places = menuFor(me);
  const account = t("account.menu", { name: me.user.display_name });
  // The name of a button holds the text it shows (WCAG 2.5.3): somebody who speaks to their computer
  // says what they read, and without a picture they read initials. After a comma, a pause when it is
  // read aloud, and not in brackets: axe leaves out what is in brackets when it compares the two.
  // The tooltip keeps the sentence alone.
  const accountName = showsInitials(me.user.avatar)
    ? `${account}, ${initials(me.user.display_name)}`
    : account;

  // The switcher: only when there is more than one workspace to open.
  const workspaces = me.workspaces.length > 1 ? me.workspaces : [];

  // Every row of the menu, in its order, as a button of the bar.
  const buttons = [
    ...workspaces.map((w) => ({
      id: workspaceRow(w.id),
      button: (
        <BarButton
          label={t("header.workspace", { name: label(w) })}
          pressed={w.id === current?.id}
          onClick={() => chooseWorkspace(w.id)}
        >
          <WorkspaceIcon workspace={w} size={22} />
        </BarButton>
      ),
    })),
    ...places.map(({ id, icon: Icon }) => ({
      id: id as string,
      button: (
        <BarButton label={t(`menu.items.${id}.label`)} onClick={() => openPanel(id)}>
          <Icon size={20} stroke={1.6} aria-hidden="true" />
        </BarButton>
      ),
    })),
    { id: "theme", button: <ThemeButton /> },
    {
      id: "logout",
      button: (
        <BarButton label={t("settings.logout")} onClick={() => logout.mutate()}>
          <IconLogout size={20} stroke={1.6} className="text-[var(--mantine-color-red-text)]" aria-hidden />
        </BarButton>
      ),
    },
  ];

  return (
    // The bar spans the width but only its contents take clicks: the orbital menu can reach under it.
    <header className="pointer-events-none fixed inset-x-0 top-0 z-10 flex items-center justify-end px-[max(32px,var(--safe-side))] pt-[var(--bar-top)] max-sm:px-4 low:px-[max(16px,var(--safe-side))]">
      <div ref={actions} className="pointer-events-auto flex min-w-0 items-center gap-2">
        <div className="shrink-0">
          <Search />
        </div>
        <TurnButton />
        <Shortcuts rows={buttons} />
        <WakeButton />
        <Inbox />
        <Menu
          opened={avatarOpen}
          onChange={setAvatarOpen}
          position="bottom-end"
          width={288}
          radius="lg"
          shadow="md"
          offset={10}
          // Fixed like the bar: while it is placed, a menu that starts past the right edge would
          // widen a phone's page, and the bar with this button would slide out of view.
          floatingStrategy="fixed"
          // The focus goes to its first row (`data-autofocus`), not to an element without a name before it.
          withInitialFocusPlaceholder={false}
        >
          <Tooltip label={account} disabled={avatarOpen}>
            <Menu.Target>
              <ActionIcon
                variant="default"
                size={40}
                radius="xl"
                aria-label={accountName}
                data-guide="avatar"
                className="shrink-0 overflow-hidden"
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
            {workspaces.length > 0 && (
              <>
                <Menu.Label>{t("workspaces.switch")}</Menu.Label>
                {workspaces.map((w, i) => (
                  <Row key={w.id} id={workspaceRow(w.id)} name={label(w)}>
                    <Menu.Item
                      data-autofocus={i === 0 || undefined}
                      // Choosing one changes what Files shows: the screenshot tour leaves it alone.
                      data-tour="skip"
                      pe={40}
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
                  </Row>
                ))}
                <Menu.Item
                  leftSection={
                    <IconUsersGroup size={17} stroke={1.6} className="text-muted" aria-hidden="true" />
                  }
                  onClick={() => openPanel("spaces")}
                >
                  {t("menu.items.spaces.label")}
                </Menu.Item>
                <Menu.Divider />
              </>
            )}
            {pages && !onPages && (
              // On a phone its button leaves the bar while the sphere speaks beside it (globals.css).
              <Menu.Item
                data-autofocus={workspaces.length === 0 || undefined}
                data-tour="skip"
                leftSection={
                  <IconLayoutDashboard size={17} stroke={1.6} className="text-muted" aria-hidden />
                }
                onClick={turn}
              >
                {t("options.units.feature_pages.name")}
              </Menu.Item>
            )}
            {places.map(({ id, icon: Icon }, i) => (
              <div key={id}>
                {id === "account" && <Menu.Divider />}
                <Row id={id} name={t(`menu.items.${id}.label`)}>
                  <Menu.Item
                    data-autofocus={(i === 0 && workspaces.length === 0 && (!pages || onPages)) || undefined}
                    pe={40}
                    data-guide={sphere ? undefined : `menu.${id}`}
                    leftSection={<Icon size={17} stroke={1.6} className="text-muted" aria-hidden="true" />}
                    onClick={() => openPanel(id)}
                  >
                    {t(`menu.items.${id}.label`)}
                  </Menu.Item>
                </Row>
              </div>
            ))}
            {me.hosting_subscription && (
              <Menu.Item
                onClick={() => openSettings("subscription")}
                data-tour="skip"
                leftSection={
                  <IconCreditCard size={17} stroke={1.6} className="text-muted" aria-hidden="true" />
                }
              >
                {t("account.subscription")}
              </Menu.Item>
            )}
            {me.hosting_account_url && !me.hosting_subscription && (
              // The way back to the hosting service. Never followed by the screenshot tour: it leaves the app.
              <Menu.Item
                component="a"
                href={me.hosting_account_url}
                data-tour="skip"
                leftSection={
                  <IconCreditCard size={17} stroke={1.6} className="text-muted" aria-hidden="true" />
                }
                rightSection={<IconExternalLink size={15} className="text-muted" aria-hidden="true" />}
              >
                {t("account.subscription")}
              </Menu.Item>
            )}
            <Menu.Divider />
            <ThemeSwitch />
            <Menu.Divider />
            <Row id="logout" name={t("settings.logout")}>
              {/* Never opened by the screenshot tour (apps/web/screenshots/record.ts). */}
              <Menu.Item
                color="red"
                data-tour="skip"
                pe={40}
                leftSection={<IconLogout size={17} stroke={1.6} aria-hidden="true" />}
                onClick={() => logout.mutate()}
              >
                {t("settings.logout")}
              </Menu.Item>
            </Row>
          </Menu.Dropdown>
        </Menu>
      </div>
    </header>
  );
}

/**
 * A row of the menu with its eye, at the far end. Shown under the pointer or the focus of the keyboard, always
 * where there is no pointer to hover with. A press leaves the focus on the eye: that alone does not keep it in sight.
 */
function Row({ id, name, children }: { id: string; name: string; children: ReactNode }) {
  return (
    <div className="group relative" data-menu-row={id}>
      {children}
      <RowEye id={id} name={name} className="!absolute end-1.5 top-1/2 -translate-y-1/2" />
    </div>
  );
}

/** Open, it adds the row to the bar at the top; closed, it takes it away. */
function RowEye({
  id,
  name,
  className = "",
  tooltip = "left",
}: {
  id: string;
  name: string;
  className?: string;
  tooltip?: "left" | "top";
}) {
  const t = useTranslations("header");
  const [chosen, choose] = useShortcuts();
  const shown = chosen.includes(id);
  const Eye = shown ? IconEyeClosed : IconEye;
  const label = t(shown ? "hide" : "show", { name });
  return (
    <Tooltip label={label} position={tooltip}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size={28}
        radius="md"
        // In a menu, what is not one of its items is one that is on or off.
        role="menuitemcheckbox"
        aria-checked={shown}
        aria-label={t("show", { name })}
        // It changes the bar, it opens nothing: the screenshot tour leaves it alone.
        data-tour="skip"
        onClick={() => choose(toggled(chosen, id))}
        className={`${className} opacity-0 focus-visible:opacity-100 group-has-[:focus-visible]:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100`}
      >
        <Eye size={16} stroke={1.7} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/**
 * The chosen rows, between the search and the notifications, which never move. Where there is not
 * enough room for all of them, they scroll in the room there is.
 */
function Shortcuts({ rows }: { rows: { id: string; button: ReactNode }[] }) {
  const t = useTranslations("header");
  const [chosen] = useShortcuts();
  const fades = useFades<HTMLDivElement>(true);
  const shown = inBar(rows, chosen);
  if (shown.length === 0) return null;
  return (
    <div
      ref={fades}
      role="group"
      aria-label={t("shortcuts")}
      data-tour="skip"
      // The margin leaves room for the ring of the focus, which a box that scrolls would cut.
      className="bar-shortcuts fades-across -m-1 flex min-w-0 max-w-[50vw] items-center gap-2 overflow-x-auto p-1 [scrollbar-width:none]"
    >
      {shown.map((r) => (
        <div key={r.id} className="shrink-0" data-shortcut={r.id}>
          {r.button}
        </div>
      ))}
    </div>
  );
}

function BarButton({
  label,
  pressed,
  onClick,
  children,
}: {
  label: string;
  pressed?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip label={label}>
      <ActionIcon
        variant="default"
        size={40}
        radius={13}
        aria-label={label}
        aria-pressed={pressed}
        onClick={onClick}
        className={pressed ? "!border-accent" : undefined}
      >
        {children}
      </ActionIcon>
    </Tooltip>
  );
}

/** Turns the home screen over (ADR-0260): the pages of the person are on its other side. */
function TurnButton() {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const offered = useOffered("pages");
  const onPages = useUi((s) => !!s.home.pages);
  const turn = useUi((s) => s.turn);
  const [pressed, setPressed] = useState(false);
  useEffect(() => {
    if (!offered) return;
    const onKey = (e: KeyboardEvent) => {
      // The key, not its letter: with Alt, a Mac writes another one.
      if (e.code !== "KeyP" || !e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      e.preventDefault();
      turn();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [offered, turn]);
  if (!offered) return null;
  const Icon = onPages ? IconPlanet : IconLayoutDashboard;
  return (
    <Explained info={tips(onPages ? "back" : "turn")} quiet={pressed}>
      <ActionIcon
        variant="default"
        size={40}
        radius={13}
        aria-label={t(onPages ? "home" : "open")}
        aria-keyshortcuts="Alt+P"
        className="bar-turn shrink-0"
        data-testid="turn"
        onPointerEnter={() => setPressed(false)}
        onBlur={() => setPressed(false)}
        onClick={() => {
          setPressed(true);
          turn();
        }}
      >
        <Icon size={20} stroke={1.6} aria-hidden="true" />
      </ActionIcon>
    </Explained>
  );
}

export const THEMES = [
  { value: "light", icon: IconSun },
  { value: "dark", icon: IconMoon },
  { value: "system", icon: IconDeviceDesktop },
] as const;

type Theme = (typeof THEMES)[number]["value"];

/** The theme of this person, and how to change it: applied at once. */
export function useTheme(): [Theme, (theme: Theme) => void] {
  const { data: me } = useMe();
  const update = useUpdateMe();
  const { setColorScheme } = useMantineColorScheme();
  return [
    (me?.user.theme ?? "system") as Theme,
    (theme) => {
      setColorScheme(theme === "system" ? "auto" : theme);
      update.mutate({ theme });
    },
  ];
}

/**
 * Light, dark, or as the device: three icons in a row, which end where the menu ends. The eye of this
 * row is before them: after them, it would leave a hole when it is not shown.
 */
function ThemeSwitch() {
  const t = useTranslations("settings");
  const [theme, setTheme] = useTheme();
  return (
    <div className="group flex items-center gap-1.5 py-1.5 pe-1.5 ps-3" data-menu-row="theme">
      <span className="min-w-0 flex-1 text-sm">{t("theme")}</span>
      {/* Beside it, the tooltip would hide the name of the row. */}
      <RowEye id="theme" name={t("theme")} className="shrink-0" tooltip="top" />
      {/* The items of a menu, not the radio buttons of a form: a menu may not hold those. */}
      <div
        role="group"
        aria-label={t("theme")}
        // A setting, not a screen: the screenshot tour leaves it alone.
        data-tour="skip"
        className="theme-switch flex shrink-0 rounded-full p-1"
      >
        {THEMES.map(({ value, icon: Icon }) => (
          <Tooltip key={value} label={t(`themes.${value}`)}>
            <UnstyledButton
              role="menuitemradio"
              aria-checked={theme === value}
              aria-label={t(`themes.${value}`)}
              onClick={() => setTheme(value)}
              className="grid h-6 w-10 place-items-center rounded-full"
            >
              <Icon size={15} stroke={1.7} aria-hidden="true" />
            </UnstyledButton>
          </Tooltip>
        ))}
      </div>
    </div>
  );
}

/** The same choice in the bar: the icon of the theme in use, and the three in a menu. */
function ThemeButton() {
  const t = useTranslations();
  const [theme, setTheme] = useTheme();
  const Now = THEMES.find((o) => o.value === theme)?.icon ?? IconDeviceDesktop;
  const label = t("header.themeNow", { theme: t(`settings.themes.${theme}`) });
  return (
    <Menu position="bottom-end" radius="lg" shadow="md" offset={10} floatingStrategy="fixed">
      <Tooltip label={label}>
        <Menu.Target>
          <ActionIcon variant="default" size={40} radius={13} aria-label={label}>
            <Now size={20} stroke={1.6} aria-hidden="true" />
          </ActionIcon>
        </Menu.Target>
      </Tooltip>
      <Menu.Dropdown p={6}>
        {THEMES.map(({ value, icon: Icon }) => (
          <Menu.Item
            key={value}
            leftSection={<Icon size={17} stroke={1.6} className="text-muted" aria-hidden="true" />}
            rightSection={
              value === theme ? <IconCheck size={15} className="text-accent" aria-hidden /> : null
            }
            aria-current={value === theme ? "true" : undefined}
            onClick={() => setTheme(value)}
          >
            {t(`settings.themes.${value}`)}
          </Menu.Item>
        ))}
      </Menu.Dropdown>
    </Menu>
  );
}
