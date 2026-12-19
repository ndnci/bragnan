"use client";

import { use, type ReactNode } from "react";
import { missingFormats, prepareFormats } from "@/i18n/browser-formats";

/**
 * Keeps the page the server wrote as it is until the browser can write numbers and dates in its
 * language too (see `browser-formats.ts`). Around the provider of next-intl, which remembers the
 * formats it finds when it starts.
 */
export function BrowserFormats({ locale, children }: { locale: string; children: ReactNode }) {
  if (typeof window !== "undefined" && process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1") prepareFormats();
  const formats = typeof window === "undefined" ? undefined : missingFormats(locale);
  if (formats) use(formats);
  return children;
}
