"use client";

import { Button } from "@mantine/core";
import { useLocalStorage } from "@mantine/hooks";
import { IconArrowBackUp, IconSparkles, IconUser } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { changesOf } from "@bragnan/client/pages";
import { errorMessage } from "@/lib/errors";
import { isOwn, useGoBack, usePageVersions, type Page, type PageVersion } from "@/lib/pages";
import { useRelativeTime } from "@/lib/time";
import { Alert } from "../Alert";
import { Explained } from "../Explain";
import { ListSkeleton, useNotify } from "../panels/ui";
import { behindUrl } from "./Behind";
import { useTone } from "./meta";
import { Miniature } from "./Miniature";

/** What a change did, in a few words. */
function useDid() {
  const t = useTranslations("pages.history.did");
  const locale = useLocale();
  return (v: PageVersion) =>
    v.going_back
      ? t("back")
      : new Intl.ListFormat(locale, { type: "unit", style: "short" }).format(
          changesOf(v.change).map(([what, count]) => (what === "looks" ? t("looks") : t(what, { count }))),
        );
}

/** Every change of a page, with what it was just before, and the way back (ADR-0291). */
export function History({ page }: { page: Page }) {
  const t = useTranslations("pages.history");
  const tips = useTranslations("tips.pages");
  const tc = useTranslations();
  const versions = usePageVersions(page.id);
  const back = useGoBack(page.id);
  const notify = useNotify();
  const ago = useRelativeTime();
  const tone = useTone();
  const did = useDid();
  if (versions.isError && !versions.data)
    return <Alert color="red">{errorMessage(versions.error, tc)}</Alert>;
  if (!versions.data) return <ListSkeleton rows={3} />;
  if (versions.data.length === 0) return <p className="m-0 text-sm text-muted">{t("none")}</p>;
  const who = (v: PageVersion) => {
    if (v.by === "") return t("who.gone");
    if (v.by_agent) return v.by == null ? t("who.agent") : t("who.agentFor", { name: v.by });
    return v.by ?? t("who.you");
  };
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">
        {t(isOwn(page) ? "intro" : "introShared")} {t("kept")}
      </p>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {versions.data.map((v) => {
          const src = behindUrl({ ...page, picture: v.picture }, true);
          const Who = v.by_agent ? IconSparkles : IconUser;
          const what = did(v);
          return (
            <li
              key={v.id}
              className="flex items-center gap-3 rounded-xl border border-line p-2 max-sm:flex-wrap"
              style={tone(v.colour)}
              data-testid="page-version"
            >
              <span className="block w-[132px] shrink-0 overflow-hidden rounded-lg max-sm:w-[104px]">
                <Miniature tiles={v.tiles} behind={src && v.picture ? { src, looks: v.picture } : null} />
              </span>
              <span className="min-w-0 flex-1 max-sm:basis-[calc(100%-120px)]">
                <span className="flex items-center gap-1.5 text-sm font-medium">
                  <Who size={15} aria-hidden="true" className="shrink-0" />
                  <span className="truncate" dir="auto">
                    {who(v)}
                  </span>
                </span>
                <span className="block text-[13px]">{what}</span>
                <span className="block text-xs text-muted">{ago(v.changed_at)}</span>
              </span>
              <Explained info={tips("goBack")}>
                <Button
                  size="compact-sm"
                  variant="light"
                  className="max-sm:ms-auto"
                  leftSection={<IconArrowBackUp size={15} aria-hidden="true" />}
                  aria-label={t("backTo", { what })}
                  loading={back.isPending && back.variables === v.id}
                  onClick={() =>
                    back.mutate(v.id, { onError: notify.error, onSuccess: () => notify.saved(t("isBack")) })
                  }
                >
                  {t("back")}
                </Button>
              </Explained>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** The assistant changed the page: for a day, one press takes it back. */
export function AgentDid({ page, onAll }: { page: Page; onAll: () => void }) {
  const t = useTranslations("pages.history");
  const tips = useTranslations("tips.pages");
  const back = useGoBack(page.id);
  const notify = useNotify();
  const ago = useRelativeTime();
  const [kept, setKept] = useLocalStorage<string | null>({
    key: `bragnan.page-kept.${page.id}`,
    defaultValue: null,
    getInitialValueInEffect: false,
  });
  const undo = page.undo;
  if (!undo || kept === undo) return null;
  return (
    <Alert color="blue" variant="light" role="status" className="page-over" data-testid="agent-did">
      <span className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span className="min-w-0 flex-1 basis-[220px]">{t("agentDid", { ago: ago(page.updated_at) })}</span>
        <Explained info={tips("goBack")}>
          <Button
            size="compact-sm"
            leftSection={<IconArrowBackUp size={15} aria-hidden="true" />}
            loading={back.isPending}
            onClick={() =>
              back.mutate(undo, { onError: notify.error, onSuccess: () => notify.saved(t("isBack")) })
            }
          >
            {t("undo")}
          </Button>
        </Explained>
        <Explained info={tips("keepChange")}>
          <Button size="compact-sm" variant="default" onClick={() => setKept(undo)}>
            {t("keep")}
          </Button>
        </Explained>
        <Button size="compact-sm" variant="subtle" onClick={onAll}>
          {t("all")}
        </Button>
      </span>
    </Alert>
  );
}
