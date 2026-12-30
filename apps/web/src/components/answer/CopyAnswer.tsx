"use client";

import { ActionIcon, Button, Menu, Tooltip } from "@mantine/core";
import {
  IconCheck,
  IconChevronDown,
  IconCopy,
  IconDownload,
  IconLink,
  IconPhoto,
  IconPin,
  IconTextSize,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type RefObject } from "react";
import { useCan, useOffered } from "@/lib/access";
import { api } from "@/lib/api";
import { unwrap } from "@bragnan/sdk";
import { asWritten, copyPicture, copyText, pictureOf, savePicture } from "@/lib/copyAnswer";
import { PinOnPage } from "../pages/PinOnPage";
import { ShareAnswer } from "./ShareAnswer";
import { useCopying } from "./useCopying";

/** Copies the answer: its text with its form at once, or a picture of it or a link to it, to choose beside. */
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
  const tg = useTranslations("pages.pin");
  const { state, run } = useCopying();
  const offered = useOffered("answer_links");
  const allowed = useCan("share_links");
  const [sharing, setSharing] = useState(false);
  const pages = useOffered("pages");
  const [pinning, setPinning] = useState(false);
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
          {pages && (
            <>
              <Menu.Divider />
              <Menu.Item
                leftSection={<IconPin size={16} aria-hidden="true" />}
                onClick={() => setPinning(true)}
              >
                {tg("menu")}
              </Menu.Item>
            </>
          )}
          {offered && allowed && (
            <>
              <Menu.Divider />
              <Menu.Item
                leftSection={<IconLink size={16} aria-hidden="true" />}
                onClick={() => setSharing(true)}
              >
                {t("share")}
              </Menu.Item>
            </>
          )}
        </Menu.Dropdown>
      </Menu>
      {pinning && <PinOnPage runId={runId} text={written} onClose={() => setPinning(false)} />}
      {sharing && <ShareAnswer runId={runId} onClose={() => setSharing(false)} />}
    </div>
  );
}
