"use client";

import { unwrap } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { api } from "./api";

/** Files about to be deleted for good: one, or all those in the trash of a space. */
type Which = { file: string } | { trash: string | undefined };

/**
 * What to say before files are deleted for good: the question, and where they are used when they are. Not knowing it
 * does not keep anyone from deleting them.
 */
export function useBeforeDeleting() {
  const t = useTranslations("files.uses");
  const format = useFormatter();
  return async (question: string, which: Which): Promise<string> => {
    const uses = await unwrap(
      "file" in which
        ? api.GET("/api/v1/files/{id}/uses", { params: { path: { id: which.file } } })
        : api.GET("/api/v1/files/trash/uses", { params: { query: { workspace_id: which.trash } } }),
    ).catch(() => null);
    if (!uses) return question;
    const places = (["conversations", "rows", "robots"] as const)
      .filter((what) => uses[what] > 0)
      .map((what) => t(what, { count: uses[what] }));
    if (places.length === 0) return question;
    const said = [question, t("in", { places: format.list(places) })];
    if (uses.conversations > 0) said.push(t("left"));
    return said.join(" ");
  };
}
