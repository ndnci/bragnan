"use client";

import { ActionIcon, Button, Chip, Group, Textarea, Tooltip } from "@mantine/core";
import { DISLIKES, DISLIKE_WORDS, dislikeMessage, type Dislike as Reason } from "@bragnan/client/dislike";
import { IconRefresh, IconShieldCheck, IconThumbDown } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useOffered } from "@/lib/access";
import { FormModal } from "../FormModal";
import type { Ask } from "./context";

/**
 * Says what is wrong with an answer, in a few presses, and asks for it again (ADR-0237): with a check before it is
 * given, when that is offered. Nothing is kept of it but the message it becomes.
 */
export function Dislike({
  question,
  over = false,
  onAsk,
  asking,
}: {
  question: string;
  /** Something else was asked after it: the message says which answer it is about. */
  over?: boolean;
  onAsk: Ask;
  asking: boolean;
}) {
  const t = useTranslations("dislike");
  const [open, setOpen] = useState(false);
  const checks = useOffered("self_check");
  const [picked, setPicked] = useState<Reason[]>([]);
  const [words, setWords] = useState("");
  const close = () => {
    setOpen(false);
    setPicked([]);
    setWords("");
  };
  const send = (check: boolean) => {
    const first = question.trim().split("\n")[0]!.slice(0, 120);
    const message = dislikeMessage(new Set(picked), words, {
      reason: (d) => t(`said.${d}`),
      again: t("again"),
      about: over && first ? t("aboutAnswer", { question: first }) : undefined,
    });
    close();
    onAsk(message, check ? { check: true } : undefined);
  };
  return (
    <>
      <Tooltip label={t("hint")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t("label")}
          onClick={() => setOpen(true)}
          data-testid="dislike"
        >
          <IconThumbDown size={18} stroke={1.7} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <FormModal opened={open} onClose={close} title={t("title")} size="md">
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm text-muted">{t("intro")}</p>
          <Chip.Group multiple value={picked} onChange={(v) => setPicked(v as Reason[])}>
            <Group gap={8} role="group" aria-label={t("reasons")}>
              {DISLIKES.map((d) => (
                <Chip key={d} value={d} variant="light">
                  {t(`reason.${d}`)}
                </Chip>
              ))}
            </Group>
          </Chip.Group>
          <Textarea
            label={t("words")}
            description={t("wordsHint")}
            autosize
            minRows={2}
            maxRows={8}
            maxLength={DISLIKE_WORDS}
            value={words}
            onChange={(e) => setWords(e.currentTarget.value)}
          />
          <div className="flex flex-wrap justify-end gap-2">
            <Tooltip label={t("redoAbout")} multiline maw={260}>
              <Button
                variant={checks ? "default" : "filled"}
                loading={asking}
                leftSection={<IconRefresh size={16} aria-hidden="true" />}
                onClick={() => send(false)}
              >
                {t("redo")}
              </Button>
            </Tooltip>
            {checks && (
              <Tooltip label={t("redoCheckedAbout")} multiline maw={260}>
                <Button
                  loading={asking}
                  leftSection={<IconShieldCheck size={16} aria-hidden="true" />}
                  onClick={() => send(true)}
                >
                  {t("redoChecked")}
                </Button>
              </Tooltip>
            )}
          </div>
        </div>
      </FormModal>
    </>
  );
}
