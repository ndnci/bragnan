"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useEffect, useState, type ImgHTMLAttributes, type ReactNode } from "react";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { Empty } from "../ui";

/** When a picture that did not come is asked for again; after the last time, its stand-in stays. */
const AGAIN_MS = [2_000, 10_000];

/**
 * A picture of the catalog (an icon, a cover, a screenshot), served by the API. One that does not come is
 * asked for again twice, then something else stands in its place: never the broken picture of the browser.
 */
export function StorePicture({
  src,
  alt,
  standIn,
  ...rest
}: Omit<ImgHTMLAttributes<HTMLImageElement>, "src"> & { src: string; alt: string; standIn: ReactNode }) {
  const [failed, setFailed] = useState({ src, times: 0, waiting: false });
  // Another picture took its place: what is known of the one before says nothing about it.
  const now = failed.src === src ? failed : { src, times: 0, waiting: false };
  useEffect(() => {
    const wait = AGAIN_MS[now.times - 1];
    if (!now.waiting || wait === undefined) return;
    const timer = setTimeout(() => setFailed({ src, times: now.times, waiting: false }), wait);
    return () => clearTimeout(timer);
  }, [src, now.times, now.waiting]);
  if (now.waiting) return <>{standIn}</>;
  return (
    // eslint-disable-next-line @next/next/no-img-element -- served by the API, behind the session
    <img
      {...rest}
      key={now.times}
      src={src}
      alt={alt}
      onError={() => setFailed({ src, times: now.times + 1, waiting: true })}
    />
  );
}

/** Whether the catalog itself says that it does not have this app or skill (any more). */
export function isGone(err: unknown): boolean {
  return (
    err instanceof ApiError && (err.status === 404 || err.fields.some((f) => f.code === "catalog_not_found"))
  );
}

/** A page of the catalog that did not come: gone for good, or something to try again, and which. */
export function PageFailure({
  error,
  gone,
  retrying,
  onRetry,
}: {
  error: unknown;
  gone: string;
  retrying: boolean;
  onRetry: () => void;
}) {
  const t = useTranslations();
  if (isGone(error)) return <Empty>{gone}</Empty>;
  return (
    <Alert color="yellow" variant="light" title={t("apps.page.failed")}>
      <div className="flex flex-col items-start gap-3">
        {Object.values(fieldErrors(error, t))[0] ?? errorMessage(error, t)}
        <Button size="compact-sm" variant="default" loading={retrying} onClick={onRetry}>
          {t("common.retry")}
        </Button>
      </div>
    </Alert>
  );
}
