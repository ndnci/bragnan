"use client";

import { Menu, UnstyledButton } from "@mantine/core";
import { IconCheck, IconChevronDown, IconUser, IconUsersGroup } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { WorkspaceLook } from "@/lib/workspaces";
import { WorkspaceIcon, useWorkspaceLabel } from "../WorkspaceIcon";

const CHIP = "inline-flex max-w-full items-center gap-1.5 rounded-full border py-0.5 text-xs";

/** Who reads the message that is being written, while a shared space is open (ADR-0271): said before it is sent. */
export function AudienceChip({
  space,
  shared,
  onChange,
}: {
  space: WorkspaceLook;
  /** Everybody in the space reads it. */
  shared: boolean;
  onChange: (shared: boolean) => void;
}) {
  const t = useTranslations("spaces.audience");
  const name = useWorkspaceLabel()(space);
  const choices = [
    { value: "me", icon: IconUser, title: t("me"), about: t("meAbout") },
    { value: "space", icon: IconUsersGroup, title: t("space", { name }), about: t("spaceAbout") },
  ];
  return (
    <Menu position="top-start" width={320} radius="lg" shadow="md">
      <Menu.Target>
        <UnstyledButton
          data-testid="audience-chip"
          className={`${CHIP} ps-2.5 pe-2 ${shared ? "border-accent text-accent" : "border-line text-muted"}`}
        >
          {shared ? (
            <WorkspaceIcon workspace={space} size={16} />
          ) : (
            <IconUser size={14} className="shrink-0" aria-hidden="true" />
          )}
          <span className="truncate">{shared ? t("space", { name }) : t("me")}</span>
          <IconChevronDown size={12} className="shrink-0" aria-hidden="true" />
        </UnstyledButton>
      </Menu.Target>
      <Menu.Dropdown>
        <Menu.Label>{t("who")}</Menu.Label>
        <Menu.RadioGroup value={shared ? "space" : "me"} onChange={(to) => onChange(to === "space")}>
          {choices.map(({ value, icon: Icon, title, about }) => (
            <Menu.RadioItem
              key={value}
              value={value}
              closeMenuOnClick
              checkIcon={<IconCheck size={15} className="text-accent" aria-hidden="true" />}
            >
              <span className="flex items-start gap-3">
                <Icon size={18} stroke={1.6} className="mt-0.5 shrink-0" aria-hidden="true" />
                <span className="min-w-0">
                  <span className="block font-medium">{title}</span>
                  <span className="block text-xs text-muted">{about}</span>
                </span>
              </span>
            </Menu.RadioItem>
          ))}
        </Menu.RadioGroup>
      </Menu.Dropdown>
    </Menu>
  );
}

/** In a conversation of a space there is nothing to choose: everybody in it reads what is written. */
export function ReadByAll({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces.audience");
  const name = useWorkspaceLabel()(space);
  return (
    <span data-testid="audience-chip" className={`${CHIP} border-accent ps-1.5 pe-2.5 text-accent`}>
      <WorkspaceIcon workspace={space} size={16} />
      <span className="truncate">{t("space", { name })}</span>
    </span>
  );
}
