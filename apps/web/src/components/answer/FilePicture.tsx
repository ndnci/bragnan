"use client";

import { UnstyledButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useContext, useState } from "react";
import { fileContentUrl } from "@/lib/api";
import { Outside } from "./outside";

/**
 * What is tried in turn. An answer names a file, never its type: what has no small copy may be a picture of
 * another kind, and what is no picture may be a video.
 */
const TRIES = ["small", "whole", "video", "gone"] as const;

/** A picture of Files, in the middle of an answer; a video is played there. */
export function FilePicture({
  id,
  alt,
  small = false,
  onOpen,
}: {
  id: string;
  alt: string;
  /** A small copy is enough. */
  small?: boolean;
  /** Shows it larger. */
  onOpen?: () => void;
}) {
  const t = useTranslations("run.created");
  const tv = useTranslations("views");
  const outside = useContext(Outside);
  const [tried, setTried] = useState(small ? 0 : 1);
  const now = TRIES[tried];
  const next = () => setTried((n) => n + 1);
  // Its place is said: whoever reads a shared answer has no way to the file.
  if (outside) return <span className="text-muted">{alt || tv("picture")}</span>;
  if (now === "gone") return <span className="text-muted">{alt ? `${alt} (${t("gone")})` : t("gone")}</span>;
  if (now === "video")
    return (
      <video
        src={fileContentUrl(id, {})}
        controls
        playsInline
        preload="metadata"
        aria-label={alt || t("video")}
        onError={next}
        className="markdown-picture"
      />
    );
  const picture = (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img
      src={now === "small" ? `/api/v1/files/${id}/picture` : fileContentUrl(id, {})}
      alt={alt}
      loading={small ? "lazy" : undefined}
      decoding="async"
      onError={next}
      className="markdown-picture"
    />
  );
  if (!onOpen) return picture;
  return (
    <UnstyledButton
      onClick={onOpen}
      aria-label={alt ? `${tv("enlarge")}: ${alt}` : tv("enlarge")}
      className="picture-open"
    >
      {picture}
    </UnstyledButton>
  );
}
