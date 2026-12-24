"use client";

import { Button, TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAppFromAnswer } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { FormModal } from "../FormModal";
import { useNotify } from "../panels/ui";

/**
 * "Make an app" (ADR-0139): the answer becomes the page of an app, as it is. The code makes it, not the
 * assistant; it opens as a draft, where the person reads what it may do before they install it.
 */
export function MakeApp({ runId, onClose }: { runId: string; onClose: () => void }) {
  const t = useTranslations("answer.app");
  const tc = useTranslations();
  const notify = useNotify();
  const make = useAppFromAnswer();
  const go = useUi((s) => s.go);
  const [title, setTitle] = useState("");
  const errs = fieldErrors(make.error, tc);
  return (
    <FormModal opened onClose={onClose} title={t("title")} size="md">
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          make.mutate(
            { run: runId, title },
            {
              onSuccess: (draft) => {
                onClose();
                go({ panel: "apps", draft: draft.id });
              },
              onError: (error) => {
                if (Object.keys(fieldErrors(error, tc)).length === 0) notify.error(error);
              },
            },
          );
        }}
      >
        <p className="m-0 text-sm">{t("intro")}</p>
        <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-sm text-muted">
          <li>{t("keeps")}</li>
          <li>{t("keys")}</li>
          <li>{t("private")}</li>
        </ul>
        <TextInput
          data-autofocus
          label={t("name")}
          description={t("nameHint")}
          value={title}
          maxLength={60}
          error={errs.title ?? errs.answer}
          onChange={(e) => setTitle(e.currentTarget.value)}
        />
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("common.cancel")}
          </Button>
          <Button type="submit" loading={make.isPending}>
            {t("make")}
          </Button>
        </div>
      </form>
    </FormModal>
  );
}
