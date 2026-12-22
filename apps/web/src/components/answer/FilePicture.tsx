"use client";

import { useTranslations } from "next-intl";
import { useState } from "react";
import { fileContentUrl } from "@/lib/api";

/** A picture of Files, in the middle of an answer; a video is played there. */
export function FilePicture({ id, alt }: { id: string; alt: string }) {
  const t = useTranslations("run.created");
  const [gone, setGone] = useState(false);
  // An answer names a file, never its type: what is no picture may be a video.
  const [video, setVideo] = useState(false);
  if (gone) return <span className="text-muted">{alt ? `${alt} (${t("gone")})` : t("gone")}</span>;
  if (video)
    return (
      <video
        src={fileContentUrl(id, {})}
        controls
        playsInline
        preload="metadata"
        aria-label={alt || t("video")}
        onError={() => setGone(true)}
        className="markdown-picture"
      />
    );
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img src={fileContentUrl(id, {})} alt={alt} onError={() => setVideo(true)} className="markdown-picture" />
  );
}
