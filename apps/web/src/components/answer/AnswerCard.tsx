"use client";

import { ActionIcon, Modal, Tooltip } from "@mantine/core";
import {
  IconArrowsMaximize,
  IconArrowsMinimize,
  IconChevronsDown,
  IconChevronsUp,
  IconFileSearch,
  IconListDetails,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, type ReactNode } from "react";
import { useFollowEnd } from "@/lib/followEnd";
import { useStepsOpen } from "@/lib/preferences";
import type { Stage } from "@/lib/runSteps";
import { useFormOpen } from "../FormModal";
import { RunSteps } from "../run/RunSteps";

/**
 * The answer of a request (ADR-0092): a card in the page, or the whole window. Once the request is
 * over, the steps it went through are at its top, shown or put away as the person last chose, for
 * every answer. While it works they are above the card, and this one only holds what is written, its
 * last words in view.
 */
export function AnswerCard({
  stages,
  done,
  writing,
  full,
  onFull,
  onDetails,
  question,
  children,
}: {
  stages: readonly Stage[];
  done: boolean;
  /** The answer is being written on this screen. */
  writing: boolean;
  full: boolean;
  onFull: (full: boolean) => void;
  /** Opens everything the request did. */
  onDetails: () => void;
  question: string;
  children: ReactNode;
}) {
  const t = useTranslations("answer");
  const [stepsOpen, setStepsOpen] = useStepsOpen();
  const stepsId = useId();
  // The live view of the browser or a form opens over the window: Escape closes it first.
  const formOpen = useFormOpen();
  const hasSteps = done && stages.length > 0;
  const { ref, ends, goTo } = useFollowEnd(writing);

  const actions = (
    <div className="flex shrink-0 items-center gap-0.5">
      {hasSteps && (
        <Tooltip label={t(stepsOpen ? "hideSteps" : "showSteps")}>
          <ActionIcon
            variant={stepsOpen ? "light" : "subtle"}
            color={stepsOpen ? "accent" : "gray"}
            size={32}
            radius="md"
            aria-label={t("steps")}
            aria-expanded={stepsOpen}
            aria-controls={stepsId}
            onClick={() => setStepsOpen(!stepsOpen)}
          >
            <IconListDetails size={18} stroke={1.7} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      <Tooltip label={t("everything")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t("everything")}
          onClick={onDetails}
        >
          <IconFileSearch size={18} stroke={1.7} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <Tooltip label={t(full ? "smaller" : "fullScreen")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t(full ? "smaller" : "fullScreen")}
          onClick={() => onFull(!full)}
        >
          {full ? (
            <IconArrowsMinimize size={18} stroke={1.7} aria-hidden="true" />
          ) : (
            <IconArrowsMaximize size={18} stroke={1.7} aria-hidden="true" />
          )}
        </ActionIcon>
      </Tooltip>
    </div>
  );
  const steps = hasSteps && (
    <div id={stepsId} hidden={!stepsOpen} className="answer-steps">
      {/* Measured when it shows: a hidden row has no width. */}
      {stepsOpen && <RunSteps stages={stages} onOpen={onDetails} />}
    </div>
  );
  const scrolls = ends.above || ends.below;
  const body = (
    <>
      <div
        ref={ref}
        role="group"
        aria-label={t("text")}
        aria-live="polite"
        aria-busy={!done}
        // Scrolls when it is long: with the keyboard too.
        tabIndex={scrolls ? 0 : undefined}
        data-scrolls={scrolls || undefined}
        className="run-answer"
      >
        {children}
      </div>
      {scrolls && (
        <div className="answer-ends">
          {ends.above && (
            <Tooltip label={t("toTop")}>
              <ActionIcon
                variant="default"
                size={30}
                radius="xl"
                aria-label={t("toTop")}
                onClick={() => goTo("top")}
              >
                <IconChevronsUp size={16} stroke={1.8} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )}
          {ends.below && (
            <Tooltip label={t("toEnd")}>
              <ActionIcon
                variant="default"
                size={30}
                radius="xl"
                aria-label={t("toEnd")}
                onClick={() => goTo("bottom")}
              >
                <IconChevronsDown size={16} stroke={1.8} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )}
        </div>
      )}
    </>
  );

  if (full)
    return (
      <Modal
        opened
        onClose={() => onFull(false)}
        fullScreen
        withCloseButton={false}
        closeOnEscape={!formOpen}
        aria-label={t("title")}
        className="answer-full"
      >
        <div className="answer-page" data-testid="answer-full">
          <div className="answer-head">
            <p className="m-0 min-w-0 flex-1 text-[15px] font-semibold [overflow-wrap:anywhere]" dir="auto">
              {question}
            </p>
            {actions}
          </div>
          {steps}
          {body}
        </div>
      </Modal>
    );
  return (
    <section aria-label={t("title")} className="answer-card" data-testid="answer-card">
      <div className="answer-head">
        <span className="min-w-0 flex-1 text-xs font-medium text-muted">{t("title")}</span>
        {actions}
      </div>
      {steps}
      {body}
    </section>
  );
}
