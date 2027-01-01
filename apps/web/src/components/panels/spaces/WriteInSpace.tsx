"use client";

import { useLocale, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { can } from "@/lib/access";
import { useAgentReady, useMe } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useSend } from "@/lib/useSend";
import type { WorkspaceLook } from "@/lib/workspaces";
import { Composer, type ComposerProps } from "../../Composer";
import { ReadByAll } from "../../composer/AudienceChip";

/** The message box of the home screen, for a conversation that everybody in a space reads: a new one, or `thread`. */
export function WriteInSpace({
  space,
  thread,
  onSent,
  ...more
}: {
  space: WorkspaceLook;
  thread?: string;
  /** The conversation it was written in. */
  onSent: (thread: string) => void;
  above?: ReactNode;
} & Partial<Pick<ComposerProps, "busy" | "onStop" | "stopping" | "onSteer" | "awaited">>) {
  const locale = useLocale();
  const tc = useTranslations("composer");
  const role = useMe().data?.role;
  const agent = useAgentReady();
  const openRequest = useUi((s) => s.openRequest);
  const { send, uploading, sending } = useSend({
    run: null,
    space: { id: space.id, thread },
    // Made private in the box: it left the space, and is on the home screen.
    onSent: (request) => (request.thread ? onSent(request.thread) : openRequest(request)),
  });
  const allowed = can(role, "ask");
  const lends = can(role, "models");
  const connects = allowed && (lends || can(role, "own_models"));
  return (
    <Composer
      {...more}
      within
      locale={locale}
      attachments
      uploading={uploading}
      canSend={allowed && (agent.ready || agent.loading)}
      onUnavailable={connects ? () => useUi.getState().connectModel(lends) : undefined}
      unavailable={allowed ? undefined : tc("roleOff")}
      together
      audience={<ReadByAll space={space} />}
      busy={more.busy || sending || uploading !== null}
      onSend={(text, files, newTopic, options) => send(text, files, newTopic, options)}
    />
  );
}
