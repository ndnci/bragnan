"use client";

import { Skeleton } from "@mantine/core";
import QRCode from "qrcode";
import { useEffect, useState } from "react";

/** A QR code, drawn in the browser: what it holds is sent nowhere. */
export function QrCode({ value, alt, size = 200 }: { value: string; alt: string; size?: number }) {
  const [drawn, setDrawn] = useState<{ value: string; url: string | null } | null>(null);
  useEffect(() => {
    let live = true;
    QRCode.toDataURL(value, { margin: 1, width: size }).then(
      (url) => live && setDrawn({ value, url }),
      // Longer than a code can hold: what it says is also written beside it.
      () => live && setDrawn({ value, url: null }),
    );
    return () => {
      live = false;
    };
  }, [value, size]);
  // Never the code of what was there before.
  if (drawn?.value !== value) return <Skeleton height={size} width={size} radius="md" className="shrink-0" />;
  if (!drawn.url) return null;
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img src={drawn.url} alt={alt} width={size} height={size} className="shrink-0 rounded-lg bg-white" />
  );
}
