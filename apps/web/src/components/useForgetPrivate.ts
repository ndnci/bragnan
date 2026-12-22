"use client";

import { useTranslations } from "next-intl";
import { useDeletePrivate } from "@/lib/api";
import { confirmAction } from "./Confirm";
import { useNotify } from "./panels/ui";

/** Deletes a private conversation before its time, or all of them (`null`), once the person is sure. */
export function useForgetPrivate(): (conversation: string | null) => Promise<void> {
  const t = useTranslations("private");
  const remove = useDeletePrivate();
  const notify = useNotify();
  return async (conversation) => {
    if (!(await confirmAction({ message: t("deleteSure"), confirmLabel: t("deleteNow"), danger: true })))
      return;
    remove.mutate(conversation, { onError: notify.error });
  };
}
