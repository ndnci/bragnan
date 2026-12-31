"use client";

import { Loader, Progress } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import type { SandboxImage } from "@/lib/api";
import { useSizes } from "./localModels/Rating";

/**
 * An image of the sandbox that is being downloaded: what it is, and how far it is as soon as the server knows. The
 * engine never says how much there is in all, so the bar counts the parts of the image.
 */
export function ImagePull({
  pull,
  className = "",
  children,
}: {
  pull: SandboxImage["pull"];
  className?: string;
  children: ReactNode;
}) {
  const t = useTranslations("settings.sandbox.pull");
  const format = useFormatter();
  const { bytes } = useSizes();
  return (
    <div className={`flex flex-col gap-1.5 text-xs text-muted ${className}`}>
      <p className="m-0 flex items-center gap-2" role="status">
        <Loader size="xs" />
        {children}
      </p>
      {pull && (
        <>
          <Progress value={pull.percent} aria-label={t("label")} animated />
          <p className="m-0" data-testid="image-pull">
            {t("so_far", {
              percent: format.number(pull.percent / 100, { style: "percent" }),
              size: bytes(pull.received_bytes),
            })}
          </p>
        </>
      )}
    </div>
  );
}
