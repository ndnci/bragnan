"use client";

import { Button, Tabs, UnstyledButton } from "@mantine/core";
import {
  IconArrowLeft,
  IconBolt,
  IconChevronRight,
  IconMessages,
  IconSettings,
  IconUsersGroup,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";
import { useOffered } from "@/lib/access";
import { usePanelPage } from "@/lib/scrollMemory";
import type { SpaceView } from "@/lib/routes";
import { useSpaceThreads } from "@/lib/spaces";
import { usePanelRoute, useUi } from "@/lib/store";
import type { WorkspaceLook } from "@/lib/workspaces";
import { WorkspaceIcon, useCurrentWorkspace, useWorkspaceLabel } from "../WorkspaceIcon";
import { SpaceAutomations } from "./spaces/Automations";
import { Conversations } from "./spaces/Conversations";
import { SpaceSettings } from "./spaces/SpaceSettings";
import { ThreadScreen } from "./spaces/ThreadScreen";
import { ListSkeleton } from "./ui";

/** The shared spaces (ADR-0271): what their members say to Bragnan together, and the settings of each. */
export default function SpacesPanel() {
  const t = useTranslations("spaces");
  const at = usePanelRoute("spaces");
  const me = useMe().data;
  const open = useCurrentWorkspace();
  const openSettings = useUi((s) => s.openSettings);
  usePanelPage(1, at.thread ?? at.space ?? "all");
  if (!me) return <ListSkeleton rows={4} />;
  const shared = me.workspaces.filter((w) => w.kind !== "personal");
  if (at.thread) return <ThreadScreen key={at.thread} id={at.thread} spaces={shared} />;
  const space =
    shared.find((w) => w.id === at.space) ??
    (at.space
      ? undefined
      : (shared.find((w) => w.id === open?.id) ?? (shared.length === 1 ? shared[0] : undefined)));
  if (space && !at.list)
    return <OneSpace space={space} view={at.view} me={me.user.id} several={shared.length > 1} />;
  if (shared.length > 0)
    return (
      <div className="flex flex-col gap-3">
        <p className="m-0 max-w-xl text-xs text-muted">{t("intro")}</p>
        <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2">
          {shared.map((w) => (
            <SpaceCard key={w.id} space={w} />
          ))}
        </ul>
      </div>
    );
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
      <IconUsersGroup size={40} stroke={1.3} className="text-accent" aria-hidden="true" />
      <h3 className="m-0 text-base font-semibold">{t("none.title")}</h3>
      <p className="m-0 max-w-md text-sm text-muted">{t("none.about")}</p>
      <Button onClick={() => openSettings("people")}>{t("none.make")}</Button>
    </div>
  );
}

function SpaceCard({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces");
  const go = useUi((s) => s.go);
  const label = useWorkspaceLabel();
  const talks = useOffered("space_threads");
  const threads = useSpaceThreads(space.id, talks).data ?? [];
  const unread = threads.filter((x) => x.unread).length;
  return (
    <li>
      <UnstyledButton
        className="flex h-full w-full items-center gap-3 rounded-2xl border border-line bg-bg p-4 hover:border-accent"
        onClick={() => go({ panel: "spaces", space: space.id })}
      >
        <WorkspaceIcon workspace={space} size={36} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-semibold">{label(space)}</span>
          <span className="block text-xs text-muted">
            {unread > 0 ? t("unread", { count: unread }) : t("conversations", { count: threads.length })}
          </span>
        </span>
        <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
      </UnstyledButton>
    </li>
  );
}

function OneSpace({
  space,
  view = "conversations",
  me,
  several,
}: {
  space: WorkspaceLook;
  view?: SpaceView;
  me: string;
  several: boolean;
}) {
  const t = useTranslations("spaces");
  const go = useUi((s) => s.go);
  const label = useWorkspaceLabel();
  const talks = useOffered("space_threads");
  const shown = talks ? view : "settings";
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <WorkspaceIcon workspace={space} size={32} />
        <h3 className="m-0 min-w-0 flex-1 truncate text-base font-semibold">{label(space)}</h3>
        {several && (
          <Button
            size="compact-sm"
            variant="subtle"
            leftSection={<IconArrowLeft size={15} aria-hidden="true" />}
            onClick={() => go({ panel: "spaces", list: true })}
          >
            {t("all")}
          </Button>
        )}
      </div>
      <Tabs
        value={shown}
        data-views
        onChange={(v) => go({ panel: "spaces", space: space.id, view: (v as SpaceView) ?? undefined })}
      >
        <Tabs.List>
          {talks && (
            <Tabs.Tab value="conversations" leftSection={<IconMessages size={16} aria-hidden="true" />}>
              {t("views.conversations")}
            </Tabs.Tab>
          )}
          {talks && (
            <Tabs.Tab value="automations" leftSection={<IconBolt size={16} aria-hidden="true" />}>
              {t("views.automations")}
            </Tabs.Tab>
          )}
          <Tabs.Tab value="settings" leftSection={<IconSettings size={16} aria-hidden="true" />}>
            {t("views.settings")}
          </Tabs.Tab>
        </Tabs.List>
      </Tabs>
      {shown === "settings" ? (
        <SpaceSettings space={space} me={me} />
      ) : shown === "automations" ? (
        <SpaceAutomations space={space} />
      ) : (
        <Conversations space={space} />
      )}
    </div>
  );
}
