"use client";

import { useTranslations } from "next-intl";
import { useState } from "react";
import { fileContentUrl } from "@/lib/api";

/** A picture of Files, in the middle of an answer. */
export function FilePicture({ id, alt }: { id: string; alt: string }) {
  const t = useTranslations("run.created");
  const [gone, setGone] = useState(false);
  if (gone) return <span className="text-muted">{alt ? `${alt} (${t("gone")})` : t("gone")}</span>;
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
    <img src={fileContentUrl(id, {})} alt={alt} onError={() => setGone(true)} className="markdown-picture" />
  );
}
