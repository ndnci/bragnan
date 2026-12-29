"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import {
  IconArrowBackUp,
  IconFolder,
  IconFolderPlus,
  IconFolderSymlink,
  IconPin,
  IconX,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMoveRunToTopic } from "@/lib/api";
import { useTopic } from "@/lib/board";
import { useClosedNotes } from "@/lib/closedNotes";
import { longLabel } from "@/lib/longLabel";
import type { RoutedContext } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { useNotify } from "../panels/ui";
import { ChangeTopic } from "./RunDetails";
import { Explained } from "../Explain";

/**
 * Where the request was filed by itself, or could be (ADR-0116): said beside the answer, with one button
 * to undo or accept it, one for a topic there is and one for a new one. Nothing when it stayed where the
 * person was. Each of them teaches where the next ones go, as saying no to a proposal does (ADR-0134).
 */
export function TopicNote({ filed, runId }: { filed: RoutedContext; runId: string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("run.filed");
  const tc = useTranslations("common");
  const notify = useNotify();
  const move = useMoveRunToTopic();
  const holdTopic = useUi((s) => s.holdTopic);
  // The assistant gives a new topic its name a moment later.
  const topic = useTopic(runId).data;
  const note = `${runId}-${filed.id}`;
  const over = useClosedNotes((s) => s.closed.includes(note));
  const close = useClosedNotes((s) => s.close);
  const { from, proposed, apart } = filed;
  // Moved since, here or on another device: there is nothing left to undo or to accept.
  const elsewhere = !!topic?.context_id && topic.context_id !== filed.id;
  if (over || elsewhere || !(from || proposed || apart !== null)) return null;
  const title = topic?.title ?? filed.title;

  const said = proposed
    ? t(proposed.id ? "looksLike" : "looksNew", { title: proposed.title })
    : from
      ? t(filed.created ? "openedNew" : "moved", { title })
      : t(filed.askedNew ? "exists" : "joined", { title });
  const act = proposed
    ? {
        label: proposed.id ? t("moveThere", { title: proposed.title }) : t("makeNew"),
        icon: proposed.id ? IconFolderSymlink : IconFolderPlus,
        to: proposed.id ? { context_id: proposed.id } : { title: proposed.title },
      }
    : from
      ? { label: t("putBack", { title: from.title }), icon: IconArrowBackUp, to: { context_id: from.id } }
      : { label: t("keepApart"), icon: IconFolderPlus, to: { title: apart || title } };
  const moved = (id: string) => {
    // The next message goes on with the topic they chose.
    holdTopic(id);
    close(note);
  };
  return (
    <div
      className="mt-2.5 flex flex-col gap-1.5 border-t border-line pt-2 text-start"
      data-testid="topic-note"
    >
      <div className="flex items-start gap-2 text-xs text-muted">
        <IconFolder size={14} className="mt-px shrink-0 text-accent" aria-hidden="true" />
        <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
          {said}
          {filed.learned && !proposed && <> {t("learned")}</>}
        </span>
        <Tooltip label={tc("close")}>
          <ActionIcon
            size="xs"
            variant="subtle"
            color="gray"
            aria-label={tc("close")}
            onClick={() => close(note)}
          >
            <IconX size={12} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 ps-[22px]">
        <Explained info={tips("topic.move")}>
          <Button
            size="compact-xs"
            variant="light"
            className="max-w-full"
            // A long title goes to the next line: cut, nobody knows where it goes back.
            styles={longLabel}
            leftSection={<act.icon size={13} aria-hidden="true" />}
            loading={move.isPending && move.variables.context_id !== filed.id}
            onClick={() =>
              move.mutate(
                { id: runId, ...act.to },
                { onSuccess: (c) => moved(c.context_id), onError: notify.error },
              )
            }
          >
            {act.label}
          </Button>
        </Explained>
        {proposed && (
          <Explained info={tips("topic.stay")}>
            <Button
              size="compact-xs"
              variant="light"
              color="gray"
              className="max-w-full"
              styles={longLabel}
              leftSection={<IconPin size={13} aria-hidden="true" />}
              loading={move.isPending && move.variables.context_id === filed.id}
              onClick={() =>
                move.mutate(
                  { id: runId, context_id: filed.id },
                  { onSuccess: (c) => moved(c.context_id), onError: notify.error },
                )
              }
            >
              {t("stay")}
            </Button>
          </Explained>
        )}
        <ChangeTopic runId={runId} current={filed.id} way="existing" onMoved={(c) => moved(c.context_id)} />
        {typeof act.to.title !== "string" && (
          <ChangeTopic runId={runId} current={filed.id} way="new" onMoved={(c) => moved(c.context_id)} />
        )}
      </div>
    </div>
  );
}
