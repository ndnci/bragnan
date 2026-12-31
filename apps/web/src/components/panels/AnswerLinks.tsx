"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconLinkOff } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useAnswerLinks, useStopAnswerLink, type AnswerLink } from "@/lib/api";
import { useSure } from "@/lib/useSure";
import { Card, useNotify } from "./ui";

/** The links that show the person's answers to others, to stop them (ADR-0158). Nothing without one. */
export function AnswerLinks() {
  const t = useTranslations("answer.share");
  const links = useAnswerLinks();
  if (!links.data?.length) return null;
  return (
    <Card id="answer-links" title={t("mine")} intro={t("mineIntro")}>
      <AnswerLinkList links={links.data} titled />
    </Card>
  );
}

export function AnswerLinkList({
  links,
  titled = false,
}: {
  links: AnswerLink[];
  /** Says which answer each one shows. */
  titled?: boolean;
}) {
  const t = useTranslations("answer.share");
  const tf = useTranslations("files.links");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const stop = useStopAnswerLink();
  const day = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("mine")}>
      {links.map((l) => (
        <li
          key={l.id}
          className="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
        >
          <span className="words min-w-0 text-xs text-muted">
            {titled && (
              <b className="block text-[13px] font-medium text-ink" dir="auto">
                {l.title}
              </b>
            )}
            {t("summary", {
              count: l.exchanges,
              created: day(l.created_at),
              expires: day(l.expires_at),
              opened: l.opened,
            })}
          </span>
          <Tooltip label={tf("revoke")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={titled ? `${tf("revoke")}: ${l.title}` : tf("revoke")}
              data-does={tf("revoke")}
              loading={stop.isPending && stop.variables === l.id}
              onClick={() =>
                void sure("answerLink", {}, () =>
                  stop.mutate(l.id, { onSuccess: () => notify.saved(), onError: notify.error }),
                )
              }
            >
              <IconLinkOff size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </li>
      ))}
    </ul>
  );
}
