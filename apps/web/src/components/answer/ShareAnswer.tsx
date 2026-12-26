"use client";

import { Button, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAnswerLinks, useShareAnswer } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { FormActions, FormModal } from "../FormModal";
import { CopyLine } from "../CopyLine";
import { AnswerLinkList } from "../panels/AnswerLinks";
import { Select } from "../Select";

const DAYS = [1, 7, 30, 90];

/** Makes a link that shows this answer, or its whole conversation, to anyone who has it (ADR-0158). */
export function ShareAnswer({ runId, onClose }: { runId: string; onClose: () => void }) {
  const t = useTranslations("answer.share");
  const tf = useTranslations("files.links");
  const tc = useTranslations();
  const links = useAnswerLinks(runId);
  const share = useShareAnswer(runId);
  const [whole, setWhole] = useState(false);
  const [days, setDays] = useState("7");
  const url = share.data?.url;
  return (
    <FormModal opened onClose={onClose} title={t("title")} size="md" guarded={!!url}>
      {url ? (
        <div className="flex flex-col gap-3" role="status">
          <span className="text-sm text-muted">{tf("once")}</span>
          <CopyLine text={url} label={tf("url")} />
          <Button className="self-end" onClick={onClose}>
            {tc("common.done")}
          </Button>
        </div>
      ) : (
        <form
          className="flex flex-col gap-4"
          aria-label={t("title")}
          onSubmit={(e) => {
            e.preventDefault();
            share.mutate({ whole, expires_in_hours: Number(days) * 24 });
          }}
        >
          <p className="m-0 text-sm">{t("intro")}</p>
          <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-sm text-muted">
            <li>{t("copy")}</li>
            <li>{t("files")}</li>
            <li>{t("stop")}</li>
          </ul>
          <SegmentedControl
            aria-label={t("what")}
            value={whole ? "whole" : "answer"}
            onChange={(v) => setWhole(v === "whole")}
            data={[
              { value: "answer", label: t("answer") },
              { value: "whole", label: t("whole") },
            ]}
          />
          {whole && <p className="m-0 text-xs text-muted">{t("wholeHint")}</p>}
          <Select
            label={tf("expires")}
            data={DAYS.map((d) => ({ value: String(d), label: tf("expiry", { hours: d * 24 }) }))}
            value={days}
            onChange={(v) => setDays(v ?? "7")}
            allowDeselect={false}
          />
          {share.error && (
            <Alert color="red" variant="light">
              {fieldErrors(share.error, tc).link ?? errorMessage(share.error, tc)}
            </Alert>
          )}
          <FormActions onCancel={onClose}>
            <Button type="submit" loading={share.isPending}>
              {tf("create")}
            </Button>
          </FormActions>
          {!!links.data?.length && (
            <section className="flex flex-col gap-2 border-t border-line pt-4">
              <h3 className="m-0 text-sm font-medium">{t("already")}</h3>
              <AnswerLinkList links={links.data} />
            </section>
          )}
        </form>
      )}
    </FormModal>
  );
}
