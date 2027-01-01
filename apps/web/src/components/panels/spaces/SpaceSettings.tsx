"use client";

import { Anchor, UnstyledButton } from "@mantine/core";
import { IconChevronRight, IconUsersGroup } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { can, useOffered } from "@/lib/access";
import { useChats, useMe } from "@/lib/api";
import { usePages } from "@/lib/pages";
import { useUi } from "@/lib/store";
import { canManage, type WorkspaceLook } from "@/lib/workspaces";
import { PageMark } from "../../pages/meta";
import { Invitations, Space } from "../PeopleSettings";
import { Card, Empty } from "../ui";

/** Everything that is set for one shared space, on one screen: who is in it, who is invited, and what is shown or said to it elsewhere. */
export function SpaceSettings({ space, me }: { space: WorkspaceLook; me: string }) {
  const role = useMe().data?.role;
  const setsUpEmail = role !== undefined && can(role, "connections");
  return (
    <div className="flex flex-col gap-4">
      <Space workspace={space} me={me} />
      {canManage(space) && (
        <Invitations shared={[space]} only instanceAdmin={false} setsUpEmail={setsUpEmail} />
      )}
      <Pages space={space} />
      <Groups space={space} />
    </div>
  );
}

/** The pages shown to everybody in the space, whoever made them. */
function Pages({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces.settings");
  const share = useTranslations("pages.share");
  const go = useUi((s) => s.go);
  const offered = useOffered("pages");
  const pages = (usePages(offered).data ?? []).filter((p) => p.spaces.includes(space.id));
  if (!offered) return null;
  return (
    <Card id="space-pages" title={t("pages")} intro={t("pagesAbout")}>
      {pages.length === 0 ? (
        <Empty>{t("noPage")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("pages")}>
          {pages.map((p) => (
            <Line
              key={p.id}
              icon={<PageMark page={p} />}
              name={p.name}
              about={p.owner != null ? share("by", { name: p.owner }) : null}
              onOpen={() => go({ panel: null, pages: p.id })}
            />
          ))}
        </ul>
      )}
      <Anchor
        component="button"
        type="button"
        size="xs"
        className="self-start"
        onClick={() => go({ panel: null, pages: true })}
      >
        {t("allPages")}
      </Anchor>
    </Card>
  );
}

/** The groups of chat apps where the members of the space are answered (ADR-0221): those the person connected. */
function Groups({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces.settings");
  const places = useTranslations("chats.places");
  const openSettings = useUi((s) => s.openSettings);
  const offered = useOffered("group_spaces");
  const groups = (useChats().data?.groups ?? []).filter((g) => g.space_id === space.id);
  if (groups.length === 0 && (!offered || !canManage(space))) return null;
  return (
    <Card id="space-groups" title={t("groups")} intro={t("groupsAbout")}>
      {groups.length === 0 ? (
        <Empty>{t("noGroup")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("groups")}>
          {groups.map((g) => (
            <Line
              key={g.id}
              icon={<IconUsersGroup size={18} className="text-accent" aria-hidden="true" />}
              name={g.title || places("unnamed")}
              onOpen={() => openSettings("chats")}
            />
          ))}
        </ul>
      )}
      <Anchor
        component="button"
        type="button"
        size="xs"
        className="self-start"
        onClick={() => openSettings("chats")}
      >
        {t("setGroups")}
      </Anchor>
    </Card>
  );
}

function Line({
  icon,
  name,
  about,
  onOpen,
}: {
  icon: ReactNode;
  name: string;
  about?: string | null;
  onOpen: () => void;
}) {
  return (
    <li>
      <UnstyledButton
        className="flex w-full items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 hover:border-accent"
        onClick={onOpen}
      >
        <span className="inline-flex shrink-0" aria-hidden="true">
          {icon}
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium" dir="auto">
            {name}
          </span>
          {about && <span className="block truncate text-xs text-muted">{about}</span>}
        </span>
        <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
      </UnstyledButton>
    </li>
  );
}
