"use client";

import { isAsking } from "@bragnan/client/asking";
import { useDebouncedValue } from "@mantine/hooks";
import { IconEye, IconEyeClosed, IconSelector, IconUsersGroup } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useFoundSpaces, useMe } from "@/lib/api";
import { useShortcuts } from "@/lib/preferences";
import { toggled, workspaceRow } from "@/lib/shortcuts";
import { spacesToShow } from "@/lib/spaceSwitch";
import { useUi } from "@/lib/store";
import { chooseWorkspace } from "@/lib/workspaces";
import { SelectIcon } from "./Select";
import { WorkspaceIcon, useCurrentWorkspace, useWorkspaceLabel } from "./WorkspaceIcon";

/**
 * The space that is open, as its icon at the end of the line of the person's name, and the list to open another
 * one. The first ones are read when the menu of the avatar opens, the others are found by their name: however many
 * there are, the menu keeps its size. Nothing for who has one space.
 */
export function SpaceSwitch({ onOpened }: { onOpened: (open: boolean) => void }) {
  const t = useTranslations();
  const { data: me } = useMe();
  const current = useCurrentWorkspace();
  const label = useWorkspaceLabel();
  const openPanel = useUi((s) => s.openPanel);
  const setAvatarOpen = useUi((s) => s.setAvatarOpen);
  const [chosen, choose] = useShortcuts();
  const [search, setSearch] = useState("");
  const typed = search.trim();
  const [q] = useDebouncedValue(typed, 200);
  const several = (me?.workspaces.length ?? 0) > 1;
  const found = useFoundSpaces(q, several);
  if (!me || !current || !several) return null;
  const name = label(current);
  const row = workspaceRow(current.id);
  const inBar = chosen.includes(row);
  const shown = spacesToShow({ found: found.data ?? [], all: me.workspaces, current, typed, label });
  const others = typed ? 0 : me.workspaces.length - shown.length;
  return (
    <SelectIcon
      role="menuitem"
      label={t("workspaces.now", { name })}
      data={shown.map((w) => ({
        value: w.id,
        label: label(w),
        icon: <WorkspaceIcon workspace={w} size={20} />,
      }))}
      value={current.id}
      onChange={(id) => {
        chooseWorkspace(id);
        setAvatarOpen(false);
      }}
      onOpened={onOpened}
      searchValue={search}
      onSearchChange={setSearch}
      searching={typed !== q || isAsking(found)}
      nothingFoundMessage={t("workspaces.notFound")}
      note={others > 0 ? t("workspaces.others", { count: others }) : undefined}
      actions={[
        {
          label: t(inBar ? "header.hide" : "header.show", { name }),
          icon: inBar ? <IconEyeClosed size={16} aria-hidden /> : <IconEye size={16} aria-hidden />,
          stays: true,
          run: () => choose(toggled(chosen, row)),
        },
        {
          label: t("menu.items.spaces.label"),
          icon: <IconUsersGroup size={16} aria-hidden />,
          run: () => {
            setAvatarOpen(false);
            openPanel("spaces");
          },
        },
      ]}
      // Choosing one changes what Files shows.
      data-tour="skip"
      className="space-switch shrink-0 rounded-lg px-1.5 py-1.5"
    >
      <span className="flex items-center gap-0.5">
        <WorkspaceIcon workspace={current} size={24} />
        <IconSelector size={14} className="text-muted" aria-hidden="true" />
      </span>
    </SelectIcon>
  );
}
