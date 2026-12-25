"use client";

import { ActionIcon, Button, Menu, Tooltip } from "@mantine/core";
import {
  IconCheck,
  IconChevronDown,
  IconCopy,
  IconDownload,
  IconPhoto,
  IconTextSize,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { RefObject } from "react";
import { api } from "@/lib/api";
import { unwrap } from "@bragnan/sdk";
import { asWritten, copyPicture, copyText, pictureOf, savePicture } from "@/lib/copyAnswer";
import { useCopying } from "./useCopying";

/** Copies the answer: its text with its form at once, or a picture of it, to choose beside. */
export function CopyAnswer({
  runId,
  text: written,
  name,
  sheet,
}: {
  runId: string;
  /** The answer as it was written. */
  text: string;
  /** What a saved picture is called. */
  name: string;
  /** What a picture shows. */
  sheet: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations("answer.copy");
  const tc = useTranslations("common");
  const { state, run } = useCopying();
  const text = () =>
    run(async () => {
      await copyText(
        unwrap(api.GET("/api/v1/runs/{id}/answer", { params: { path: { id: runId } } })).catch(() =>
          asWritten(written),
        ),
      );
      return "copied";
    });
  const picture = (save: boolean) =>
    run(async () => {
      if (!sheet.current) throw new Error("nothing to draw");
      const drawn = pictureOf(sheet.current);
      if (!save) return copyPicture(drawn, name);
      savePicture(await drawn, name);
      return "saved";
    });

  return (
    <div className="flex items-center" role="group" aria-label={t("label")}>
      <Tooltip label={t("text")}>
        <Button
          variant="subtle"
          color="gray"
          size="compact-sm"
          h={32}
          px={8}
          radius="md"
          fw={500}
          className="copy-answer"
          leftSection={
            state === "done" ? (
              <IconCheck size={18} stroke={1.7} aria-hidden="true" />
            ) : (
              <IconCopy size={18} stroke={1.7} aria-hidden="true" />
            )
          }
          aria-label={t("text")}
          loading={state === "working"}
          onClick={() => void text()}
        >
          {tc("copy")}
        </Button>
      </Tooltip>
      <Menu position="bottom-end" withinPortal>
        <Tooltip label={t("more")}>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              color="gray"
              size={32}
              w={20}
              miw={20}
              radius="md"
              aria-label={t("more")}
            >
              <IconChevronDown size={14} stroke={1.8} aria-hidden="true" />
            </ActionIcon>
          </Menu.Target>
        </Tooltip>
        <Menu.Dropdown>
          <Menu.Item leftSection={<IconTextSize size={16} aria-hidden="true" />} onClick={() => void text()}>
            {t("text")}
          </Menu.Item>
          <Menu.Item
            leftSection={<IconPhoto size={16} aria-hidden="true" />}
            onClick={() => void picture(false)}
          >
            {t("picture")}
          </Menu.Item>
          <Menu.Item
            leftSection={<IconDownload size={16} aria-hidden="true" />}
            onClick={() => void picture(true)}
          >
            {t("save")}
          </Menu.Item>
        </Menu.Dropdown>
      </Menu>
    </div>
  );
}
