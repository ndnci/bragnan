"use client";

import { Textarea } from "@mantine/core";
import { useTranslations } from "next-intl";
import { MOST_QR, siteAddress, type TileConfig } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { QrCode } from "../QrCode";

/** Something to read with a phone: an address, or some words. What it says is written under it. */
export function QrTile({ text }: { text: string }) {
  const t = useTranslations("pages.tile");
  const site = /^https?:/i.test(text) ? siteAddress(text) : null;
  return (
    <div className="page-qr">
      <QrCode value={text} alt={t("qrAlt")} size={640} />
      {site ? (
        <a
          className="max-w-full truncate text-xs"
          href={site}
          target="_blank"
          rel="noopener noreferrer nofollow"
        >
          {siteOf(site)}
        </a>
      ) : (
        <span className="max-w-full truncate text-xs text-muted" dir="auto" title={text}>
          {text}
        </span>
      )}
    </div>
  );
}

export function QrField({
  config,
  error,
  onChange,
}: {
  config: TileConfig;
  error?: string;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.tile");
  return (
    <Textarea
      data-autofocus
      label={t("qr")}
      description={t("qrAbout")}
      autosize
      minRows={2}
      maxRows={8}
      maxLength={MOST_QR}
      value={config.text ?? ""}
      error={error}
      onChange={(e) => onChange({ text: e.currentTarget.value })}
    />
  );
}
