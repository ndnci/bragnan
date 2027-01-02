"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useBrief } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useTimeZone } from "@/lib/zoned";
import { AnswerValues } from "../answer/context";
import { Markdown } from "../Markdown";
import { Failed } from "./parts";
import { NotYet } from "./things";
import { TileSkeleton } from "./Waiting";

/** What the last morning brief of whoever looks said, and when the next one comes. */
export function BriefTile() {
  const t = useTranslations("pages.brief");
  const tb = useTranslations("brief");
  const format = useFormatter();
  const tz = useTimeZone();
  const openSettings = useUi((s) => s.openSettings);
  const read = useBrief();
  if (read.isError && !read.data) return <Failed error={read.error} />;
  if (!read.data) return <TileSkeleton kind="brief" />;
  const { brief, last } = read.data;
  const day = (at: string, timeZone = tz) =>
    format.dateTime(new Date(at), {
      weekday: "long",
      day: "numeric",
      month: "long",
      hour: "numeric",
      minute: "2-digit",
      timeZone,
    });
  const next = brief?.on && brief.next_at ? tb("next", { when: day(brief.next_at, brief.timezone) }) : null;
  if (!last)
    return brief ? (
      <p className="m-0 text-sm text-muted">{next ?? tb("pausedHint")}</p>
    ) : (
      <NotYet label={t("set")} onClick={() => openSettings("brief")}>
        {t("none")}
      </NotYet>
    );
  return (
    <div className="flex flex-col gap-2">
      <time className="text-xs text-muted first-letter:uppercase" dateTime={last.at}>
        {day(last.at)}
      </time>
      {/* What lives in it is read through the request it is the answer of (ADR-0138). */}
      <AnswerValues id={last.run_id} asking={false} written over>
        <Markdown views source={last.text} className="answer-text" />
      </AnswerValues>
      {next && <p className="m-0 mt-1 text-xs text-muted">{next}</p>}
    </div>
  );
}
