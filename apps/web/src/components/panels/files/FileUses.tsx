"use client";

import { Button } from "@mantine/core";
import { unwrap, type Schemas } from "@bragnan/sdk";
import {
  IconChevronDown,
  IconChevronRight,
  IconChevronUp,
  IconMessage,
  IconRobot,
  IconTable,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useId, useState, type ReactNode } from "react";
import { api } from "@/lib/api";
import { answerConfirm } from "@/lib/confirm";
import { AppLink } from "../../AppLink";

type Uses = Schemas["FileUses"];

/** Files about to be deleted for good: one, or all those in the trash of a space. */
type Which = { file: string } | { trash: string | undefined };

/**
 * What to say before files are deleted for good: the question, and where they are used when they are. Not knowing it
 * does not keep anyone from deleting them.
 */
export function useBeforeDeleting() {
  return async function before(question: string, which: Which): Promise<ReactNode> {
    const uses = await unwrap(
      "file" in which
        ? api.GET("/api/v1/files/{id}/uses", { params: { path: { id: which.file } } })
        : api.GET("/api/v1/files/trash/uses", { params: { query: { workspace_id: which.trash } } }),
    ).catch(() => null);
    if (!uses || uses.conversations + uses.rows + uses.robots === 0) return question;
    return <UsedIn question={question} uses={uses} names={!("file" in which)} />;
  };
}

const ICONS: Record<string, typeof IconMessage> = {
  conversation: IconMessage,
  row: IconTable,
  robot: IconRobot,
};
const isKind = (kind: string): kind is "conversation" | "row" | "robot" => kind in ICONS;

/** The question, how many places use the files, and each of them behind a button, to go and see. */
function UsedIn({ question, uses, names }: { question: string; uses: Uses; names: boolean }) {
  const t = useTranslations("files.uses");
  const format = useFormatter();
  const [open, setOpen] = useState(false);
  const list = useId();
  const counts = (["conversations", "rows", "robots"] as const).filter((what) => uses[what] > 0);
  const more = uses.conversations + uses.rows + uses.robots - uses.places.length;
  return (
    <div className="flex flex-col items-start gap-3">
      <p className="m-0">{question}</p>
      <p className="m-0">
        <strong className="font-semibold">
          {t("in", { places: format.list(counts.map((what) => t(what, { count: uses[what] }))) })}
        </strong>
        {uses.conversations > 0 && ` ${t("left")}`}
      </p>
      <Button
        size="compact-sm"
        variant="light"
        color="accent"
        rightSection={
          open ? (
            <IconChevronUp size={14} aria-hidden="true" />
          ) : (
            <IconChevronDown size={14} aria-hidden="true" />
          )
        }
        aria-expanded={open}
        aria-controls={list}
        onClick={() => setOpen(!open)}
      >
        {open ? t("hide") : t("show")}
      </Button>
      {open && (
        <ul
          id={list}
          className="m-0 flex max-h-64 w-full list-none flex-col gap-1 overflow-y-auto p-0"
          aria-label={t("list")}
        >
          {uses.places.map((place, i) => {
            const Icon = ICONS[place.kind] ?? IconMessage;
            const title = place.title ?? (isKind(place.kind) ? t(place.kind) : place.kind);
            const about = [place.within, names && format.list(place.files)].filter((x) => x && x !== title);
            const said = (
              <>
                <Icon size={16} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
                <span className="flex min-w-0 flex-col">
                  <span className="line-clamp-2 [overflow-wrap:anywhere]">{title}</span>
                  {about.length > 0 && (
                    <span className="text-xs text-muted [overflow-wrap:anywhere]">{about.join(" · ")}</span>
                  )}
                </span>
              </>
            );
            const line = "flex w-full items-start gap-2 rounded-lg px-2 py-1.5 text-start";
            return (
              <li key={place.link ?? i}>
                {place.link ? (
                  <AppLink
                    href={place.link}
                    className={`${line} text-inherit no-underline hover:bg-surface-2 focus-visible:bg-surface-2`}
                    onFollow={() => answerConfirm(false)}
                  >
                    {said}
                    <IconChevronRight
                      size={16}
                      className="ms-auto mt-0.5 shrink-0 text-muted rtl:rotate-180"
                      aria-hidden="true"
                    />
                  </AppLink>
                ) : (
                  <span className={line}>{said}</span>
                )}
              </li>
            );
          })}
          {more > 0 && <li className="px-2 py-1 text-xs text-muted">{t("more", { count: more })}</li>}
        </ul>
      )}
    </div>
  );
}
