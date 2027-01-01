"use client";

import { ApiError } from "@bragnan/sdk";
import { NO_OPTIONS, type RequestOptions } from "@bragnan/client/requestLimits";
import { signalUniverse } from "@bragnan/presence/universe";
import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState } from "react";
import type { OutgoingFile } from "@/components/Composer";
import { choicePlace } from "@/components/composer/ModelPicker";
import { useNotify } from "@/components/panels/ui";
import { useCurrentWorkspace } from "@/components/WorkspaceIcon";
import { useOffered } from "./access";
import { modelChoiceKeys, uploadFile, useStartRun } from "./api";
import { errorMessage, saidHere } from "./errors";
import { threadKeys } from "./spaces";
import type { Private } from "./requestLimits";
import { useUi, type ShownRequest } from "./store";

/** Says why something did not leave: what keeps the person from going on is said where it can be mended. */
export function useSaysFailure() {
  const t = useTranslations();
  const notify = useNotify();
  return (e: unknown) => {
    if (e instanceof ApiError && e.blocked) return notify.error(e);
    notifications.show({
      message: errorMessage(e, t),
      color: "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  };
}

/**
 * Sends what is written in the message box, from the home screen and from a page (ADR-0260): its files go to Files
 * first, then with the message.
 */
export function useSend({
  run,
  near,
  space = null,
  onSent,
}: {
  /** The request on screen, which the message goes on with. */
  run: ShownRequest | null;
  /** The topic it was opened by, a hint and not an order: a request about something else leaves it (ADR-0116). */
  near?: string | null;
  /** The shared space whose members all read it (ADR-0271), and the conversation it goes on with. */
  space?: { id: string; thread?: string } | null;
  onSent: (request: ShownRequest) => void;
}) {
  const t = useTranslations();
  const notify = useNotify();
  const qc = useQueryClient();
  const fail = useSaysFailure();
  const startRun = useStartRun();
  const place = choicePlace(useCurrentWorkspace());
  const mayAccept = useOffered("accept_all");
  /** Progress (0..1) of the files. */
  const [uploading, setUploading] = useState<number | null>(null);

  /** Resolves to false when the message did not leave. */
  const send = async (
    text: string,
    files: OutgoingFile[],
    newTopic: boolean,
    /** Deep research, a budget and a time of its own (ADR-0098). */
    options: RequestOptions = NO_OPTIONS,
    /** Files already in Files: those of a request asked again. `edits`: the message it is asked instead of. */
    again: { ids: string[]; names: string[]; edits?: string } = { ids: [], names: [] },
    /** The first conversation: the assistant gets to know the person. */
    introduction = false,
  ): Promise<boolean> => {
    signalUniverse({ type: "sent" });
    const attachments = [...again.ids];
    // Made private, or said again in its place: it stays with the person.
    const shared = options.private || again.edits ? null : space;
    if (files.some((f) => !f.sent)) {
      setUploading(0);
      try {
        for (const [i, { file, name, sent }] of files.entries()) {
          const id =
            sent ??
            (
              await uploadFile(file, { name, for_message: true, workspace_id: shared?.id }, (p) =>
                setUploading((i + p) / files.length),
              )
            ).id;
          attachments.push(id);
        }
      } catch (e) {
        fail(e);
        return false;
      } finally {
        setUploading(null);
      }
    } else attachments.push(...files.flatMap((f) => f.sent ?? []));
    let sent: (ok: boolean) => void = () => undefined;
    const left = new Promise<boolean>((resolve) => (sent = resolve));
    // A model chosen for this message only goes with it (ADR-0076); the open space's setting applies.
    const next = useUi.getState().nextModel;
    // Private: a conversation of its own, unless the one on screen is private in the same way already.
    const apart =
      !!shared || !!again.edits || newTopic || (options.private !== null && options.private !== run?.private);
    startRun.mutate(
      {
        text,
        new_topic: newTopic,
        attachments,
        conversation_id: apart ? undefined : run?.conversationId,
        near_context_id: apart ? undefined : (near ?? undefined),
        private: options.private ?? undefined,
        model: next ? { provider_id: next.provider_id, model: next.model } : undefined,
        workspace_id: shared?.id ?? place ?? undefined,
        thread_id: shared?.thread,
        shared: (shared && !shared.thread) || undefined,
        research: options.research || undefined,
        thinking: options.thinking ?? undefined,
        urgent: options.urgent || undefined,
        check: options.check || undefined,
        // A new conversation starts as the message box showed; one that goes on is as it was left.
        accept_all: mayAccept && (apart || !run) ? options.acceptAll : undefined,
        fast: options.fast || undefined,
        goal: options.goal || undefined,
        budget_micros: options.budgetMicros ?? undefined,
        time_limit_min: options.minutes ?? undefined,
        introduction: introduction || undefined,
        // The composer showed all that went with the message: what was taken away stays away.
        ...(again.edits && { edits: again.edits, as_sent: true }),
      },
      {
        onSuccess: (created) => {
          if (next) useUi.getState().setNextModel(null);
          onSent({
            id: created.run.id,
            question: text,
            files: [...again.names, ...files.map((f) => f.label)],
            conversationId: created.run.conversation_id,
            private: created.run.thread_id ? null : (created.run.private as Private | null | undefined),
            thread: created.run.thread_id,
            acceptAll: created.run.accept_all === true,
            fresh: true,
            edits: again.edits,
          });
          if (created.run.thread_id) void qc.invalidateQueries({ queryKey: threadKeys.all });
          else if (created.run.private) void qc.invalidateQueries({ queryKey: ["runs", "private"] });
          sent(true);
        },
        onError: (e) => {
          if (again.edits && e instanceof ApiError && e.code === "conflict") {
            saidHere(e);
            notify.warn(t("message.notYours"));
          } else fail(e);
          // A refused choice: what the server says now replaces what the composer showed.
          if (e instanceof ApiError && e.fields.some((f) => f.field === "model" || f.field === "kept_model"))
            void qc.invalidateQueries({ queryKey: modelChoiceKeys.all });
          sent(false);
        },
      },
    );
    return left;
  };

  return { send, uploading, sending: startRun.isPending };
}
