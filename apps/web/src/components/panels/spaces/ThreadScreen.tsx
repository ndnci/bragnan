"use client";

import { ActionIcon, Button, Loader, TextInput, Tooltip } from "@mantine/core";
import {
  IconArrowLeft,
  IconBell,
  IconBellOff,
  IconBolt,
  IconPaperclip,
  IconPencil,
  IconTrash,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Projection } from "@bragnan/presence/projection";
import { Alert } from "@/components/Alert";
import { useCancelRun, useMe, useRetryRun, useSteerRun, useWorkspaceMembers } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { forgetOne } from "@/lib/runsOver";
import {
  useDeleteThread,
  useMarkThread,
  useRenameThread,
  useSpaceThread,
  type Said,
  type SpaceThread,
} from "@/lib/spaces";
import { useUi } from "@/lib/store";
import { KeptAsSaid } from "@/lib/versions";
import { useRelativeTime } from "@/lib/time";
import { useSaysFailure, useSend } from "@/lib/useSend";
import { useSure } from "@/lib/useSure";
import type { WorkspaceLook } from "@/lib/workspaces";
import { Avatar } from "../../Avatar";
import { Explained, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Markdown } from "../../Markdown";
import { RunResult } from "../../RunResult";
import { AnswerValues, type Ask } from "../../answer/context";
import { ListSkeleton, useNotify } from "../ui";
import { WriteInSpace } from "./WriteInSpace";

const OVER = new Set(["succeeded", "failed", "cancelled"]);
/** Closer than this to the end, it follows what is written. */
const NEAR = 120;
const nothing = () => undefined;

/** One conversation of a space: what everybody asked and was answered, and the box to go on with it. */
export function ThreadScreen({ id, spaces }: { id: string; spaces: WorkspaceLook[] }) {
  const t = useTranslations("spaces");
  const tc = useTranslations();
  const read = useSpaceThread(id);
  const mark = useMarkThread(id);
  const go = useUi((s) => s.go);
  const thread = read.data?.pages[0]?.thread;
  const said = useMemo(() => saidIn(read.data?.pages), [read.data]);
  const space = spaces.find((w) => w.id === thread?.workspace_id);

  // Read as long as it is on screen.
  const unread = thread?.unread ?? false;
  const { mutate: seen } = mark;
  useEffect(() => {
    if (!unread) return;
    const tell = () => document.visibilityState === "visible" && seen({ seen: true });
    tell();
    document.addEventListener("visibilitychange", tell);
    return () => document.removeEventListener("visibilitychange", tell);
  }, [unread, seen, said.length]);

  // It opens at its end, and stays there while it grows, unless the person went up to read.
  const end = useRef<HTMLDivElement>(null);
  const last = said.at(-1);
  const grown = `${last?.run_id} ${last?.status}`;
  const first = useRef(true);
  useLayoutEffect(() => {
    const el = end.current;
    if (!el || !last) return;
    const near = el.getBoundingClientRect().top - window.innerHeight < NEAR;
    if (first.current || near || last.mine) el.scrollIntoView({ block: "end" });
    first.current = false;
  }, [grown, last]);

  if (read.isError && !read.data) return <Alert color="red">{errorMessage(read.error, tc)}</Alert>;
  if (!thread || !space) return <ListSkeleton rows={5} />;
  return (
    <div className="flex min-h-full flex-col gap-4">
      <Head thread={thread} onBack={() => go({ panel: "spaces", space: space.id })} />
      {read.hasNextPage && (
        <Button
          variant="subtle"
          size="xs"
          className="self-center"
          loading={read.isFetchingNextPage}
          onClick={() => void read.fetchNextPage()}
        >
          {t("older")}
        </Button>
      )}
      <ol className="m-0 flex flex-1 list-none flex-col gap-6 p-0">
        {said.map((s) => (
          <Exchange key={s.run_id} said={s} space={space} thread={id} />
        ))}
      </ol>
      <div className="sticky bottom-0 z-[1] bg-surface pt-2">
        <ThreadBox thread={thread} space={space} said={said} />
      </div>
      {/* After the box, not in it: what sticks to the screen is always in sight, and nothing would move. */}
      <div ref={end} className="-mt-4" />
    </div>
  );
}

/** What was said in the pages that were read, in the order it was. */
export const saidIn = (pages: readonly { said: Said[] }[] = []): Said[] =>
  [...pages].reverse().flatMap((p) => p.said);

/** The box to go on with a conversation. While the person's own request is at work, it stops it or adds to it. */
export function ThreadBox({
  thread,
  space,
  said,
}: {
  thread: SpaceThread;
  space: WorkspaceLook;
  said: readonly Said[];
}) {
  const t = useTranslations("spaces");
  const tr = useTranslations("run");
  const notify = useNotify();
  const fail = useSaysFailure();
  const cancel = useCancelRun();
  const steer = useSteerRun();
  const awaits = useUi((s) => s.awaits);
  const own = said.findLast((s) => s.mine && !s.automation && !OVER.has(s.status));
  if (!thread.writes) return <p className="m-0 pb-2 text-xs text-muted">{t("onlyRead")}</p>;
  return (
    <WriteInSpace
      space={space}
      thread={thread.id}
      onSent={nothing}
      busy={own !== undefined}
      awaited={own !== undefined && awaits === own.run_id}
      onStop={() => own && cancel.mutate(own.run_id, { onError: fail })}
      stopping={own !== undefined && cancel.variables === own.run_id && !cancel.isError}
      onSteer={(text) =>
        own &&
        steer.mutate(
          { id: own.run_id, text },
          {
            onSuccess: () => notify.saved(tr(awaits === own.run_id ? "saidInstead" : "steered")),
            onError: fail,
          },
        )
      }
    />
  );
}

function Head({ thread, onBack }: { thread: SpaceThread; onBack: () => void }) {
  const t = useTranslations("spaces");
  const tips = useTranslations("tips.spaces");
  const tc = useTranslations("common");
  const notify = useNotify();
  const sure = useSure();
  const [naming, setNaming] = useState<string | null>(null);
  const rename = useRenameThread(thread.id);
  const remove = useDeleteThread(thread.id);
  const mark = useMarkThread(thread.id);
  return (
    // In sight from the end of a long conversation, where it opens.
    <div className="sticky top-0 z-[1] flex items-center gap-2 border-b border-line bg-surface pb-2">
      <Tooltip label={t("back")}>
        <ActionIcon variant="subtle" color="gray" aria-label={t("back")} onClick={onBack}>
          <IconArrowLeft size={18} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <div className="min-w-0 flex-1">
        <h3 className="m-0 truncate text-base font-semibold" dir="auto">
          {thread.title}
        </h3>
        <p className="m-0 truncate text-xs text-muted">{thread.people.join(", ")}</p>
      </div>
      <Explained info={tips(thread.automatic ? "toldAutomatic" : "told")}>
        <Button
          size="compact-sm"
          variant={thread.told ? "light" : "subtle"}
          aria-pressed={thread.told}
          classNames={{ section: "max-sm:m-0" }}
          leftSection={
            thread.told ? (
              <IconBell size={15} aria-hidden="true" />
            ) : (
              <IconBellOff size={15} aria-hidden="true" />
            )
          }
          loading={mark.isPending && mark.variables.told !== undefined}
          onClick={() => mark.mutate({ told: !thread.told }, { onError: notify.error })}
        >
          <span className="max-sm:sr-only">
            {thread.automatic
              ? t(thread.told ? "automations.told" : "automations.notTold")
              : t(thread.told ? "told.on" : "told.off")}
          </span>
        </Button>
      </Explained>
      {thread.writes && (
        <Tooltip label={t("rename")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("rename")}
            onClick={() => setNaming(thread.title)}
          >
            <IconPencil size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      {thread.deletes && (
        <Tooltip label={t("delete")}>
          <ActionIcon
            variant="subtle"
            color="red"
            aria-label={t("delete")}
            loading={remove.isPending}
            onClick={() =>
              void sure("spaceThread", { name: thread.title }, () =>
                remove.mutate(undefined, { onSuccess: onBack, onError: notify.error }),
              )
            }
          >
            <IconTrash size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      <FormModal opened={naming !== null} onClose={() => setNaming(null)} title={t("rename")} size="sm">
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            rename.mutate(naming ?? "", { onSuccess: () => setNaming(null), onError: notify.error });
          }}
        >
          <TextInput
            label={t("name")}
            description={t("nameAbout")}
            value={naming ?? ""}
            maxLength={120}
            data-autofocus
            onChange={(e) => setNaming(e.currentTarget.value)}
          />
          <FormActions onCancel={() => setNaming(null)}>
            <SubmitButton loading={rename.isPending} disabled={!naming?.trim()}>
              {tc("save")}
            </SubmitButton>
          </FormActions>
        </form>
      </FormModal>
    </div>
  );
}

/** What one member asked, and what they were answered. */
export function Exchange({ said, space, thread }: { said: Said; space: WorkspaceLook; thread: string }) {
  const t = useTranslations("spaces");
  const ago = useRelativeTime();
  const me = useMe().data?.user;
  const members = useWorkspaceMembers(space.id).data;
  // What an automation asked is nobody's message, its owner's neither.
  const right = said.mine && !said.automation;
  // The person's own request is followed step by step; it stays as it is once it is over.
  const [followed] = useState(said.mine && !said.automation && !OVER.has(said.status));
  const { send, sending } = useSend({ run: null, space: { id: space.id, thread }, onSent: nothing });
  const ask: Ask = (text) => void send(text, [], false);
  return (
    <li data-testid="space-said" className="flex flex-col gap-3">
      <div className={`flex items-start gap-2.5 ${right ? "flex-row-reverse" : ""}`}>
        {said.automation ? (
          <span className="grid size-7 shrink-0 place-items-center rounded-full bg-accent/15 text-accent">
            <IconBolt size={15} aria-hidden="true" />
          </span>
        ) : (
          <Avatar
            name={said.who}
            avatar={said.mine ? me?.avatar : members?.find((m) => m.user_id === said.user_id)?.avatar}
            size={28}
          />
        )}
        <div className={`flex min-w-0 max-w-[85%] flex-col gap-1 ${right ? "items-end" : ""}`}>
          <span className="text-xs text-muted">
            {said.automation
              ? t("automations.by", { automation: said.automation, name: said.who })
              : said.mine
                ? t("you")
                : said.who}{" "}
            · {ago(said.asked_at)}
          </span>
          {!followed && said.asked.trim() !== "" && (
            <p
              className="m-0 whitespace-pre-wrap break-words rounded-2xl bg-[var(--mantine-color-default-hover)] px-3.5 py-2 text-sm"
              dir="auto"
            >
              {said.asked}
            </p>
          )}
          {said.files.map((name) => (
            <span key={name} className="inline-flex max-w-full items-center gap-1 text-xs text-muted">
              <IconPaperclip size={13} className="shrink-0" aria-hidden="true" />
              <span className="truncate">{name}</span>
            </span>
          ))}
        </div>
      </div>
      {followed ? (
        <KeptAsSaid.Provider value={true}>
          <Followed said={said} onAsk={ask} asking={sending} />
        </KeptAsSaid.Provider>
      ) : said.answer ? (
        <AnswerValues
          id={said.run_id}
          ask={said.mine ? ask : undefined}
          asking={sending}
          written
          over={!said.mine}
        >
          <Markdown views source={said.answer} className="answer-text" />
        </AnswerValues>
      ) : (
        <State said={said} />
      )}
    </li>
  );
}

/** Where a request without an answer is, for who did not ask it. */
function State({ said }: { said: Said }) {
  const t = useTranslations("spaces.state");
  const values = { name: said.who };
  if (said.status === "failed" || said.status === "cancelled")
    return <p className="m-0 text-sm text-muted">{t(said.status)}</p>;
  return (
    <p className="m-0 flex items-center gap-2 text-sm text-muted">
      <Loader size={14} aria-hidden="true" />
      {t(said.status === "waiting_user" || said.status === "paused" ? "waits" : "works", values)}
    </p>
  );
}

function Followed({ said, onAsk, asking }: { said: Said; onAsk: Ask; asking: boolean }) {
  const fail = useSaysFailure();
  const retry = useRetryRun();
  const [tries, setTries] = useState(0);
  const [projection] = useState(() => new Projection(null));
  const [under, setUnder] = useState<HTMLDivElement | null>(null);
  const onPhase = useCallback(() => undefined, []);
  return (
    <>
      <RunResult
        key={tries}
        thread
        low
        bare
        aside={false}
        runId={said.run_id}
        question={said.asked}
        beside={null}
        under={under}
        overhead={null}
        projection={projection}
        discreet={false}
        onPhase={onPhase}
        onReading={nothing}
        onAsk={onAsk}
        onRetry={(anew) =>
          anew
            ? onAsk(said.asked)
            : retry.mutate(
                { id: said.run_id },
                {
                  onSuccess: () => {
                    forgetOne(said.run_id);
                    setTries((n) => n + 1);
                  },
                  onError: fail,
                },
              )
        }
        asking={asking || retry.isPending}
        onTopicRequest={nothing}
      />
      <div ref={setUnder} />
    </>
  );
}
