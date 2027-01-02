"use client";

import { Alert } from "@/components/Alert";
import { UnstyledButton } from "@mantine/core";
import { IconBell, IconBolt, IconMessages } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { errorMessage } from "@/lib/errors";
import { useSpaceThreads, type SpaceThread } from "@/lib/spaces";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import type { WorkspaceLook } from "@/lib/workspaces";
import { WriteInSpace } from "./WriteInSpace";
import { ListSkeleton } from "../ui";

/** What the members of a space said to Bragnan together, the last conversation first, and the box to begin another. */
export function Conversations({ space }: { space: WorkspaceLook }) {
  const t = useTranslations("spaces");
  const tc = useTranslations();
  const go = useUi((s) => s.go);
  const threads = useSpaceThreads(space.id);
  return (
    <div className="flex flex-col gap-4">
      {space.role === "viewer" ? (
        <p className="m-0 text-xs text-muted">{t("onlyRead")}</p>
      ) : (
        <WriteInSpace space={space} onSent={(thread) => go({ panel: "spaces", thread })} />
      )}
      {threads.isError && !threads.data ? (
        <Alert color="red">{errorMessage(threads.error, tc)}</Alert>
      ) : !threads.data ? (
        <ListSkeleton rows={4} />
      ) : threads.data.length === 0 ? (
        <div className="flex flex-col items-center gap-2 px-6 py-8 text-center">
          <IconMessages size={36} stroke={1.3} className="text-accent" aria-hidden="true" />
          <h4 className="m-0 text-sm font-semibold">{t("empty.title")}</h4>
          <p className="m-0 max-w-md text-sm text-muted">{t("empty.about")}</p>
        </div>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("views.conversations")}>
          {threads.data.map((x) => (
            <ThreadLine key={x.id} thread={x} onOpen={() => go({ panel: "spaces", thread: x.id })} />
          ))}
        </ul>
      )}
    </div>
  );
}

/** One conversation in a list: who is in it, what was said last, and whether there is something new. */
export function ThreadLine({
  thread,
  within = false,
  onOpen,
}: {
  thread: SpaceThread;
  /** In a widget: a line of its list, without a frame of its own. */
  within?: boolean;
  onOpen: () => void;
}) {
  const t = useTranslations("spaces");
  const ago = useRelativeTime();
  return (
    <li>
      <UnstyledButton
        data-testid="space-thread"
        className={
          within
            ? "flex w-full items-start gap-2.5 rounded-lg px-2 py-1.5 hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]"
            : "flex w-full items-start gap-3 rounded-xl border border-line bg-bg px-4 py-3 hover:border-accent"
        }
        onClick={onOpen}
      >
        <span
          className={`mt-1.5 size-2 shrink-0 rounded-full ${thread.unread ? "bg-accent" : "bg-transparent"}`}
          aria-hidden="true"
        />
        <span className="min-w-0 flex-1">
          <span
            className={`block truncate text-sm ${thread.unread ? "font-semibold" : "font-medium"}`}
            dir="auto"
          >
            {thread.title}
            {thread.unread && <span className="sr-only">, {t("new")}</span>}
          </span>
          {thread.last && thread.last !== thread.title && (
            <span className="block truncate text-xs text-muted" dir="auto">
              {thread.last}
            </span>
          )}
          <span className="mt-0.5 block truncate text-xs text-muted">
            {thread.automatic && (
              <IconBolt
                size={12}
                className="me-1 inline align-[-1px] text-accent"
                aria-label={t("automations.badge")}
              />
            )}
            {thread.people.join(", ")} · {ago(thread.updated_at)}
          </span>
        </span>
        {thread.told && <IconBell size={15} className="mt-1 shrink-0 text-muted" aria-label={t("told.on")} />}
      </UnstyledButton>
    </li>
  );
}
