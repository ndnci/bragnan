"use client";

import { ActionIcon, Menu, Tooltip } from "@mantine/core";
import {
  IconBolt,
  IconBoltOff,
  IconCheck,
  IconColumns3,
  IconCopy,
  IconDots,
  IconFileText,
  IconPencil,
  IconRefresh,
  IconRotateClockwise,
  IconTrash,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { isCut, useRunLimits, useSetUrgent, wholeQuestion } from "@/lib/api";
import { asWritten, copyText } from "@/lib/copyAnswer";
import { useDeleteRequest } from "@/lib/deleteRequest";
import { useOffered } from "@/lib/access";
import { useUi } from "@/lib/store";
import { useCanEdit } from "@/lib/versions";
import { useUrgentRule } from "@/lib/preferences";
import { useCopying } from "../answer/useCopying";
import { useNotify } from "../panels/ui";
import { WholeMessage } from "./WholeMessage";

/** A finger that stays this long on a message asks what can be done with it. */
const LONG_MS = 450;
/** Further than this, it scrolls. */
const MOVED = 10;

/** Something to do with a message. */
interface Action {
  id: string;
  label: string;
  icon: Icon;
  danger?: boolean;
  /** Why it cannot be done now. */
  off?: string;
  /** What it does, when its name alone does not say it. */
  about?: string;
  run: () => void;
}

/** How a request is launched again. */
export interface Again {
  /** It failed or was stopped: it can go on with what it had found. */
  goesOn: boolean;
  /** Its message can be answered from the beginning. */
  anew: boolean;
  launch: (anew: boolean) => void;
}

/** The menu of a message, and what its bubble needs so that a long press opens it on a touch screen. */
export function useMessageMenu() {
  const [opened, setOpened] = useState(false);
  /** All of the message is in its window. */
  const [whole, setWhole] = useState(false);
  const wait = useRef(0);
  const from = useRef<{ x: number; y: number } | null>(null);
  /** Lifting the finger that opened it does not close it. */
  const since = useRef(0);
  useEffect(() => () => window.clearTimeout(wait.current), []);
  const press = useMemo(() => {
    const stop = () => {
      window.clearTimeout(wait.current);
      from.current = null;
    };
    return {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        stop();
        if (e.pointerType !== "touch" || (e.target as Element).closest("button:not([data-words]), a")) return;
        from.current = { x: e.clientX, y: e.clientY };
        wait.current = window.setTimeout(() => {
          since.current = performance.now();
          setOpened(true);
        }, LONG_MS);
      },
      onPointerMove: (e: PointerEvent<HTMLElement>) => {
        const at = from.current;
        if (at && Math.hypot(e.clientX - at.x, e.clientY - at.y) > MOVED) stop();
      },
      onPointerUp: stop,
      onPointerCancel: stop,
      // The menu of the browser would come over this one; a mouse keeps its own.
      onContextMenu: (e: MouseEvent<HTMLElement>) => {
        if ((e.nativeEvent as globalThis.PointerEvent).pointerType === "touch" || from.current)
          e.preventDefault();
      },
    };
  }, []);
  const change = (open: boolean) => {
    if (open || performance.now() - since.current > LONG_MS * 2) setOpened(open);
  };
  const showWhole = (show: boolean) => {
    // Lifting the finger that opened the menu is not a press on the message.
    if (!show || performance.now() - since.current > LONG_MS * 2) setWhole(show);
  };
  return { opened, change, whole, showWhole, press };
}

/** Beside what the person asked: the menu of what can be done with it, which shows for a moment that it is copied. */
export function MessageTools({
  runId,
  question,
  busy,
  cut = isCut(question),
  menu,
  onEdit,
  again,
}: {
  runId: string;
  question: string;
  /** It is not over. */
  busy: boolean;
  /** The bubble does not show all of it. */
  cut?: boolean;
  menu: Omit<ReturnType<typeof useMessageMenu>, "press">;
  /** Opens the message to change it; none for words that the person did not write. */
  onEdit?: () => void;
  /** Launches the request again; none while nothing is known of how it ended. */
  again?: Again;
}) {
  const t = useTranslations("message");
  const tc = useTranslations("answer.copy");
  const tu = useTranslations("urgent");
  const notify = useNotify();
  const copying = useCopying();
  const remove = useDeleteRequest(runId);
  const canEdit = useCanEdit();
  const canCompare = useOffered("compare_models");
  const openCompare = useUi((s) => s.openCompare);
  // Whether it is urgent is asked once its menu is open.
  const now = useRunLimits(runId, false, busy && menu.opened).data;
  const [rule] = useUrgentRule();
  const setUrgent = useSetUrgent();
  const urgent = now?.urgent ?? false;
  const actions: Action[] = [
    ...(cut ? [{ id: "whole", label: t("whole"), icon: IconFileText, run: () => menu.showWhole(true) }] : []),
    {
      id: "copy",
      label: tc("asked"),
      icon: IconCopy,
      run: () =>
        void copying.run(async () => {
          await copyText(wholeQuestion(runId, question).then(asWritten));
          return "copied";
        }),
    },
    ...(again?.goesOn && !busy
      ? [
          {
            id: "goOn",
            label: t("again.name"),
            icon: IconRefresh,
            about: t("again.goesOn"),
            run: () => again.launch(false),
          },
        ]
      : []),
    ...(again?.anew && !busy
      ? [
          {
            id: "anew",
            label: t(again.goesOn ? "again.anew" : "again.name"),
            icon: again.goesOn ? IconRotateClockwise : IconRefresh,
            about: t("again.about"),
            run: () => again.launch(true),
          },
        ]
      : []),
    ...(canEdit && onEdit
      ? [
          {
            id: "edit",
            label: t("edit"),
            icon: IconPencil,
            off: busy ? t("editWorking") : undefined,
            run: onEdit,
          },
        ]
      : []),
    ...(canCompare
      ? [
          {
            id: "compare",
            label: t("compare.menu"),
            icon: IconColumns3,
            off: busy ? t("compare.working") : undefined,
            run: () => openCompare(runId),
          },
        ]
      : []),
    ...(busy
      ? [
          {
            id: "urgent",
            label: tu(urgent ? "unmark" : "mark"),
            icon: urgent ? IconBoltOff : IconBolt,
            off: !urgent && rule === "off" ? tu("hint.off") : undefined,
            run: () => setUrgent.mutate({ id: runId, urgent: !urgent }, { onError: notify.error }),
          },
        ]
      : []),
    {
      id: "delete",
      label: t("delete"),
      icon: IconTrash,
      danger: true,
      off: busy ? t("working") : undefined,
      run: () => void remove(),
    },
  ];
  const Mark = copying.state === "done" ? IconCheck : IconDots;
  return (
    <span className="asked-tools over-sky" data-no-picture>
      <Menu opened={menu.opened} onChange={menu.change} position="bottom-start" withinPortal>
        <Tooltip label={t("options")}>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              color="gray"
              size={32}
              radius="xl"
              aria-label={t("options")}
              loading={copying.state === "working"}
            >
              <Mark size={17} stroke={1.7} aria-hidden="true" />
            </ActionIcon>
          </Menu.Target>
        </Tooltip>
        <Menu.Dropdown>
          {actions.map(({ id, label, icon: Sign, danger, off, about, run }) => (
            <Menu.Item
              key={id}
              color={danger ? "red" : undefined}
              disabled={!!off}
              data-reason-shown
              leftSection={<Sign size={16} aria-hidden="true" />}
              onClick={run}
            >
              {label}
              {(off ?? about) && (
                <small className="block max-w-64 text-[11px] whitespace-normal">{off ?? about}</small>
              )}
            </Menu.Item>
          ))}
        </Menu.Dropdown>
      </Menu>
      {menu.whole && <WholeMessage runId={runId} question={question} onClose={() => menu.showWhole(false)} />}
    </span>
  );
}
