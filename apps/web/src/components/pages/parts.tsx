"use client";

import { useTranslations } from "next-intl";
import { errorMessage } from "@/lib/errors";
import { Alert } from "../Alert";

/** A line of a list on a page that opens something. */
export const ROW =
  "flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-start text-sm hover:bg-[color-mix(in_srgb,var(--accent)_8%,transparent)]";

export function Failed({ error }: { error: unknown }) {
  const tc = useTranslations();
  return <Alert color="red">{errorMessage(error, tc)}</Alert>;
}
