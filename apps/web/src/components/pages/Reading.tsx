"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useApiConnections } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { useReadValue, type PageValue } from "@/lib/values";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";

type LiveProblem = Parameters<ReturnType<typeof useTranslations<"views.live">>>[0] & `problems.${string}`;

/** Why nothing was read in an API, or done there, in words. */
export function useApiProblem() {
  const t = useTranslations("pages.data.api");
  const tl = useTranslations("views.live");
  return (code: string, api?: string): string => {
    const name = api ?? t("yourApi");
    if (code === "ask") return t("ask");
    if (code === "nothing_there") return t("nothingThere", { api: name });
    const key = `problems.${code}` as LiveProblem;
    return tl.has(key) ? tl(key, { api: name }) : t("old");
  };
}

export const ApiProblem = ({ code, api }: { code: string; api?: string }) => useApiProblem()(code, api);

/**
 * How fresh a value read in an API is, and why it is not when it could not be read. Its owner can ask for it at once;
 * anyone else only learns that it may be old. `always`: with a button even when all is well, as in the settings.
 */
export function ReadingOf({
  value,
  always,
}: {
  value: Partial<Pick<PageValue, "id" | "access" | "source" | "reading">>;
  always?: boolean;
}) {
  const t = useTranslations("pages.data.api");
  const tips = useTranslations("tips.pages");
  const relative = useRelativeTime();
  const notify = useNotify();
  const own = value.access === "own";
  const source = value.source as { from: string; connection_id?: string } | null | undefined;
  const connections = useApiConnections(own && source?.from === "api").data;
  const read = useReadValue();
  const { reading, id } = value;
  if (!reading || !id) return null;
  const { read_at, problem } = reading;
  const when = read_at ? t("read", { when: relative(read_at) }) : problem ? null : t("never");
  const again = own && (always || problem) && (
    <Explained info={tips("dataRead")}>
      <Button
        size="compact-xs"
        variant="light"
        loading={read.isPending}
        onClick={() => read.mutate({ id, pressed: true }, { onError: notify.error })}
      >
        {t("now")}
      </Button>
    </Explained>
  );
  if (problem)
    return (
      <Notice tone="warn" className="mt-1.5">
        <span className="flex flex-col items-start gap-1.5">
          <span>
            {own ? (
              <ApiProblem
                code={problem}
                api={connections?.find((c) => c.id === source?.connection_id)?.name}
              />
            ) : (
              t("old")
            )}{" "}
            {own && !reading.next_at && problem !== "ask" && `${t("stopped")} `}
            {when}
          </span>
          {again}
        </span>
      </Notice>
    );
  return (
    <span className="flex items-center gap-2 text-xs text-muted">
      {when}
      {again}
    </span>
  );
}
