"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, Highlight, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconDownload, IconListDetails, IconSearch, IconTrash, IconUpload } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAddKnowledge,
  useKnowledgeBase,
  useMe,
  useRemoveKnowledge,
  useSearchKnowledge,
  useSourceChunks,
} from "@/lib/api";
import { excerpt, queryWords } from "@/lib/passage";
import { GiveFile } from "../../files/ChooseFile";
import { DisabledReason, InfoBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { MAX_BYTES, useAccept } from "./Documents";
import { NotRead } from "./reading";
import { usePanelPage } from "@/lib/scrollMemory";
import { usePanelRoute, useUi } from "@/lib/store";
import { Select } from "../../Select";

type Source = Schemas["Source"];

function statusColor(s: string) {
  return s === "indexed" ? "accent" : s === "failed" ? "red" : "yellow";
}

/** The knowledge base of each shared space the person belongs to (ADR-0073). */
export function Knowledge() {
  const t = useTranslations("memory.knowledge");
  const { data: me } = useMe();
  const spaces = (me?.workspaces ?? []).filter((w) => w.kind !== "personal");
  const { id: chosen } = usePanelRoute("memory");
  const go = useUi((s) => s.go);
  usePanelPage(2, chosen ?? "first");
  if (!me) return <ListSkeleton />;
  if (spaces.length === 0) {
    return (
      <Card id="knowledge-title" title={t("title")} intro={t("intro")}>
        <Empty>{t("noSpace")}</Empty>
      </Card>
    );
  }
  const space = spaces.find((w) => w.id === chosen) ?? spaces[0]!;
  return (
    <div className="flex flex-col gap-4">
      {spaces.length > 1 && (
        <Select
          label={t("space")}
          data={spaces.map((w) => ({ value: w.id, label: w.name }))}
          value={space.id}
          onChange={(id) => id && go({ panel: "memory", tab: "knowledge", id })}
          allowDeselect={false}
          className="max-w-xs"
        />
      )}
      <Base key={space.id} workspace={space.id} name={space.name} />
    </div>
  );
}

function Base({ workspace, name }: { workspace: string; name: string }) {
  const t = useTranslations("memory.knowledge");
  const base = useKnowledgeBase(workspace);
  const add = useAddKnowledge(workspace);
  const notify = useNotify();
  const accept = useAccept();
  const manage = base.data?.access === "manage";
  return (
    <>
      <Card
        id="knowledge-title"
        title={t("titleOf", { space: name })}
        intro={t("intro")}
        actions={
          <GiveFile
            accept={accept}
            onChange={(file) => {
              if (!file) return;
              if (file.size > MAX_BYTES) {
                notify.error(new Error(t("tooLarge")));
                return;
              }
              add.mutate(file, {
                onError: notify.error,
                onSuccess: (r) => notify.saved(r.queued ? t("added") : t("unchanged")),
              });
            }}
          >
            {(props) => (
              <DisabledReason reason={base.data && !manage ? t("onlyAdmins") : null}>
                <Button
                  {...props}
                  size="compact-sm"
                  leftSection={<IconUpload size={14} aria-hidden="true" />}
                  loading={add.isPending}
                  disabled={!manage}
                >
                  {t("add")}
                </Button>
              </DisabledReason>
            )}
          </GiveFile>
        }
      >
        {!base.data ? (
          <ListSkeleton />
        ) : base.data.documents.length === 0 ? (
          <Empty>{manage ? t("emptyAdmin") : t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("documents")}>
            {base.data.documents.map((s) => (
              <Row key={s.id} source={s} workspace={workspace} manage={manage} />
            ))}
          </ul>
        )}
      </Card>
      {base.data && base.data.documents.length > 0 && <Search workspace={workspace} />}
    </>
  );
}

function Search({ workspace }: { workspace: string }) {
  const t = useTranslations("memory.knowledge");
  const [q, setQ] = useState("");
  const [debounced] = useDebouncedValue(q, 300);
  const hits = useSearchKnowledge(workspace, debounced);
  return (
    <Card id="knowledge-search" title={t("search")} intro={t("searchIntro")}>
      <TextInput
        leftSection={<IconSearch size={16} aria-hidden="true" />}
        placeholder={t("searchPlaceholder")}
        aria-label={t("search")}
        value={q}
        onChange={(e) => setQ(e.currentTarget.value)}
      />
      {debounced.trim().length >= 2 &&
        (!hits.data ? (
          <ListSkeleton rows={2} />
        ) : hits.data.length === 0 ? (
          <Empty>{t("noResults")}</Empty>
        ) : (
          <ol className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("results")}>
            {hits.data.map((h) => (
              <li key={h.id} className="rounded-xl border border-line bg-surface px-3 py-2 text-sm">
                <p className="m-0 text-xs font-medium text-muted">
                  {h.citation.source_title}
                  {h.citation.heading ? ` · ${h.citation.heading}` : ""}
                </p>
                <Highlight
                  component="p"
                  highlight={queryWords(debounced)}
                  highlightStyles={{
                    backgroundColor: "var(--mantine-color-accent-light)",
                    color: "inherit",
                    borderRadius: 3,
                    fontWeight: 600,
                  }}
                  className="m-0 mt-1 whitespace-pre-line text-sm"
                >
                  {excerpt(h.content, debounced)}
                </Highlight>
              </li>
            ))}
          </ol>
        ))}
    </Card>
  );
}

function Row({ source: s, workspace, manage }: { source: Source; workspace: string; manage: boolean }) {
  const t = useTranslations("memory.knowledge");
  const tm = useTranslations("memory");
  const format = useFormatter();
  const remove = useRemoveKnowledge(workspace);
  const notify = useNotify();
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const chunks = useSourceChunks(open ? s.id : null);
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-[10rem] flex-1">
          <p className="m-0 truncate text-sm font-medium">{s.title}</p>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
            <InfoBadge
              info={tm(`documents.statusesInfo.${s.status}`)}
              size="xs"
              variant="light"
              color={statusColor(s.status)}
            >
              {tm(`documents.statuses.${s.status}`)}
            </InfoBadge>
            <span>{format.number(s.bytes / 1024, { maximumFractionDigits: 0 })} KB</span>
            {s.version > 1 && <span>· {tm("memories.version", { n: s.version })}</span>}
            <span aria-hidden="true">·</span>
            <span>
              {t("addedBy", {
                name: s.owner_name ?? t("you"),
                date: format.dateTime(new Date(s.created_at), { dateStyle: "medium" }),
              })}
            </span>
          </div>
          <NotRead source={s} />
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <DisabledReason reason={s.status === "indexed" ? null : tm(`documents.statusesInfo.${s.status}`)}>
            <ActionIcon
              variant={open ? "light" : "subtle"}
              color={open ? "accent" : "gray"}
              aria-label={tm("documents.passagesButton")}
              aria-expanded={open}
              disabled={s.status !== "indexed"}
              onClick={() => setOpen(!open)}
            >
              <IconListDetails size={16} />
            </ActionIcon>
          </DisabledReason>
          <Tooltip label={tm("documents.download")}>
            <ActionIcon
              component="a"
              href={`/api/v1/memory/sources/${s.id}/original`}
              variant="subtle"
              color="gray"
              aria-label={tm("documents.download")}
            >
              <IconDownload size={16} />
            </ActionIcon>
          </Tooltip>
          {manage && (
            <Tooltip label={t("remove")}>
              <ActionIcon
                variant="subtle"
                color="red"
                aria-label={t("remove")}
                onClick={() => setConfirming(true)}
              >
                <IconTrash size={16} />
              </ActionIcon>
            </Tooltip>
          )}
        </div>
      </div>
      {open && (
        <div className="flex max-h-72 flex-col gap-2 overflow-y-auto border-t border-line pt-3">
          {!chunks.data ? (
            <ListSkeleton />
          ) : (
            chunks.data.map((c) => (
              <div key={c.id} className="rounded-lg bg-bg px-3 py-2 text-xs">
                {c.heading && <p className="m-0 mb-1 font-semibold">{c.heading}</p>}
                <p className="m-0 whitespace-pre-wrap">{c.content}</p>
              </div>
            ))
          )}
        </div>
      )}
      <FormModal opened={confirming} onClose={() => setConfirming(false)} title={t("removeTitle")} size="md">
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm">{t("removeConfirm", { title: s.title })}</p>
          <FormActions onCancel={() => setConfirming(false)}>
            <Button
              color="red"
              loading={remove.isPending}
              onClick={() =>
                remove.mutate(s.id, {
                  onError: notify.error,
                  onSuccess: () => {
                    setConfirming(false);
                    notify.saved(t("removed"));
                  },
                })
              }
            >
              {t("remove")}
            </Button>
          </FormActions>
        </div>
      </FormModal>
    </li>
  );
}
