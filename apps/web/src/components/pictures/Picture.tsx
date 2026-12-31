"use client";

import { UnstyledButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useContext, useState } from "react";
import { FilePicture } from "../answer/FilePicture";
import { Outside } from "../answer/outside";

/** A picture of Files, or one of a page the assistant read: the server fetches it, never this browser. */
export interface Shown {
  file?: string;
  /** Its address on this instance. */
  src?: string;
  caption?: string;
  /** The page it comes from. */
  link?: string;
  /** Its size, when it is known before it comes: its place is kept. */
  width?: number;
  height?: number;
}

/** The address, on this instance, of a picture of a web page shown in the answer of a request. */
export const webPicture = (runId: string, address: string) =>
  `/api/v1/runs/${runId}/picture?url=${encodeURIComponent(address)}`;

export function Picture({
  picture: { file, src, caption = "", width, height },
  small = false,
  onOpen,
}: {
  picture: Shown;
  small?: boolean;
  onOpen?: () => void;
}) {
  const t = useTranslations("views");
  const outside = useContext(Outside);
  const [gone, setGone] = useState(false);
  if (file && !outside) return <FilePicture id={file} alt={caption} small={small} onOpen={onOpen} />;
  if (!src || gone) return <span className="picture-gone">{caption || t("picture")}</span>;
  const picture = (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img
      src={src}
      alt={caption}
      width={width}
      height={height}
      loading="lazy"
      decoding="async"
      onError={() => setGone(true)}
      className="markdown-picture"
    />
  );
  if (!onOpen) return picture;
  return (
    <UnstyledButton
      onClick={onOpen}
      aria-label={caption ? `${t("enlarge")}: ${caption}` : t("enlarge")}
      className="picture-open"
    >
      {picture}
    </UnstyledButton>
  );
}
