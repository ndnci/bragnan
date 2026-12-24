"use client";

import { ActionIcon, Menu, Tooltip } from "@mantine/core";
import {
  IconCheck,
  IconChevronDown,
  IconCopy,
  IconDownload,
  IconPhoto,
  IconTextSize,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type RefObject } from "react";
import { api } from "@/lib/api";
import { unwrap } from "@bragnan/sdk";
import { asWritten, copyPicture, copyText, pictureOf, savePicture } from "@/lib/copyAnswer";
import { useNotify } from "../panels/ui";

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
  const notify = useNotify();
  const [state, setState] = useState<"idle" | "working" | "done">("idle");
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const run = async (work: () => Promise<"copied" | "saved">) => {
    setState("working");
    try {
      const how = await work();
      setState("done");
      notify.saved(t(how));
    } catch {
      setState("idle");
      notify.warn(t("failed"));
      return;
    }
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("idle"), 2000);
  };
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
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t("text")}
          loading={state === "working"}
          onClick={() => void text()}
        >
          {state === "done" ? (
            <IconCheck size={18} stroke={1.7} aria-hidden="true" />
          ) : (
            <IconCopy size={18} stroke={1.7} aria-hidden="true" />
          )}
        </ActionIcon>
      </Tooltip>
      <Menu position="bottom-end" withinPortal>
        <Menu.Target>
          <Tooltip label={t("more")}>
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
          </Tooltip>
        </Menu.Target>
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
