"use client";

import { Button, Modal } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useState } from "react";
import { useWholeQuestion } from "@/lib/api";
import { asWritten, copyText } from "@/lib/copyAnswer";
import { useCopying } from "../answer/useCopying";

/** What the person asked, all of it, in a window of its own: a bubble shows its first lines only. */
export function WholeMessage({
  runId,
  question,
  onClose,
}: {
  runId: string;
  question: string;
  onClose: () => void;
}) {
  const t = useTranslations("message");
  const tc = useTranslations();
  const copying = useCopying();
  const whole = useWholeQuestion(runId, question, true);
  const copied = copying.state === "done";
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("yours")}
      size="lg"
      centered
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <p className="m-0 whitespace-pre-wrap text-sm leading-relaxed [overflow-wrap:anywhere]" dir="auto">
        {whole}
      </p>
      <div className="mt-4 flex justify-end">
        <Button
          variant="default"
          loading={copying.state === "working"}
          leftSection={
            copied ? <IconCheck size={16} aria-hidden="true" /> : <IconCopy size={16} aria-hidden="true" />
          }
          onClick={() =>
            void copying.run(async () => {
              await copyText(Promise.resolve(asWritten(whole)));
              return "copied";
            })
          }
        >
          {tc("answer.copy.asked")}
        </Button>
      </div>
    </Modal>
  );
}

/** Whether the lines an element may show are not enough for its text, and what goes on that element. */
export function useCut(): [boolean, (el: HTMLElement | null) => (() => void) | undefined] {
  const [cut, setCut] = useState(false);
  const watch = useCallback((el: HTMLElement | null) => {
    if (!el) return;
    const look = () => setCut(el.scrollHeight > el.clientHeight + 1);
    const seen = new ResizeObserver(look);
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  return [cut, watch];
}
