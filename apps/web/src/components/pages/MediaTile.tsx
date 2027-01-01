"use client";

import { ActionIcon, Anchor, Button, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { IconExternalLink, IconMusic, IconPlayerPlayFilled, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { PLAYERS } from "@bragnan/client/media";
import { siteAddress, type TileConfig } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { fileContentUrl, useFile, useMe } from "@/lib/api";
import { PlayerFrame, PlayerMark, usePlayer } from "../answer/views/Media";
import { ListSkeleton } from "../panels/ui";
import { FileField } from "./fields";

/** A video or a sound, ready to play: one of the files, or its page on another site (ADR-0288). */
export function MediaTile({ config, title }: { config: TileConfig; title: string | null }) {
  if (config.file_id) return <Own key={config.file_id} id={config.file_id} />;
  return config.url ? <Elsewhere key={config.url} url={config.url} title={title} /> : null;
}

function Own({ id }: { id: string }) {
  const t = useTranslations("pages.media");
  const file = useFile(id);
  const [failed, setFailed] = useState(false);
  if (failed || (file.isError && !file.data)) return <p className="m-0 text-sm text-muted">{t("gone")}</p>;
  if (!file.data) return <ListSkeleton rows={2} />;
  const { name, mime } = file.data;
  const src = fileContentUrl(id);
  if (mime.startsWith("video/"))
    return (
      <video
        className="block h-full min-h-0 w-full rounded-xl bg-black object-contain"
        src={src}
        controls
        preload="metadata"
        aria-label={name}
        onError={() => setFailed(true)}
      />
    );
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3">
      <span className="grid size-16 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <IconMusic size={32} stroke={1.5} aria-hidden="true" />
      </span>
      <p className="m-0 max-w-full truncate text-sm font-medium" dir="auto">
        {name}
      </p>
      <audio
        className="w-full"
        src={src}
        controls
        preload="metadata"
        aria-label={name}
        onError={() => setFailed(true)}
      />
    </div>
  );
}

/** Nothing is asked of the other site before the person presses (ADR-0180). */
function Elsewhere({ url, title }: { url: string; title: string | null }) {
  const t = useTranslations("views.media");
  const player = usePlayer(url);
  const [playing, setPlaying] = useState(false);
  const name = player?.name ?? siteOf(url);
  const said = title ?? t(player?.kind ?? "link", { name });
  const open = (
    <Anchor
      href={url}
      target="_blank"
      rel="noopener noreferrer nofollow"
      className="inline-flex items-center gap-1 text-xs"
    >
      {t("open", { name })}
      <IconExternalLink size={13} aria-hidden="true" />
    </Anchor>
  );
  if (player && playing)
    return (
      <div className="flex h-full flex-col gap-1">
        <PlayerFrame player={player} title={said} fills />
        <div className="flex items-center justify-between">
          {open}
          <Tooltip label={t("stop")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              size={28}
              aria-label={t("stop")}
              onClick={() => setPlaying(false)}
            >
              <IconX size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </div>
      </div>
    );
  return (
    <div className="flex min-h-full flex-col items-center justify-center gap-3 text-center">
      <span className="grid size-16 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <PlayerMark player={player} size={34} stroke={1.5} />
      </span>
      <p className="m-0 max-w-full text-sm font-medium [overflow-wrap:anywhere]" dir="auto">
        {said}
      </p>
      {player && (
        <Button
          size="sm"
          leftSection={<IconPlayerPlayFilled size={15} aria-hidden="true" />}
          onClick={() => setPlaying(true)}
        >
          {t("play")}
        </Button>
      )}
      {open}
      {player && (
        <p className="m-0 max-w-[420px] text-xs text-muted">{t("before", { name, play: t("play") })}</p>
      )}
    </div>
  );
}

/** What plays: the page of a video or a sound, or one of the files. */
export function MediaFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.media");
  const tt = useTranslations("pages.tile");
  const tips = useTranslations("tips.pages");
  const format = useFormatter();
  const [from, setFrom] = useState(config.file_id ? "file" : "link");
  const [left, setLeft] = useState(false);
  const url = config.url ?? "";
  const address = siteAddress(url);
  const plays = usePlayer(address ?? "");
  const on = !!useMe().data?.features?.includes("outside_media");
  return (
    <>
      <SegmentedControl
        fullWidth
        aria-label={t("from")}
        value={from}
        data={[
          { value: "link", label: t("link") },
          { value: "file", label: t("file") },
        ]}
        onChange={(now) => {
          setFrom(now);
          onChange({});
        }}
      />
      {from === "link" ? (
        <div className="flex flex-col gap-1.5">
          <TextInput
            data-autofocus
            type="url"
            inputMode="url"
            label={t("url")}
            description={t("urlAbout", { sites: format.list(PLAYERS) })}
            placeholder="https://"
            maxLength={2000}
            value={url}
            error={errors.url ?? (left && url.trim() && !address ? tt("linkWrong") : undefined)}
            onBlur={() => setLeft(true)}
            onFocus={() => setLeft(false)}
            onChange={(e) => onChange({ url: e.currentTarget.value })}
          />
          {address && !plays && <p className="m-0 text-xs text-muted">{t(on ? "noPlayer" : "off")}</p>}
        </div>
      ) : (
        <FileField
          focused
          id={config.file_id}
          label={t("own")}
          description={tt("imageAbout")}
          placeholder={t("choose")}
          nothing={t("none")}
          upload={t("upload")}
          uploadInfo={tips("uploadMedia")}
          accept="video/*,audio/*"
          fits={(mime) => mime.startsWith("video/") || mime.startsWith("audio/")}
          error={errors.file_id}
          onChange={(file_id) => onChange(file_id ? { file_id } : {})}
        />
      )}
    </>
  );
}
