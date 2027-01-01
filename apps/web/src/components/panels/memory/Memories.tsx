"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, Modal, SegmentedControl, Textarea, TextInput, Tooltip } from "@mantine/core";
import {
  IconCheck,
  IconDownload,
  IconInfoCircle,
  IconPencil,
  IconPlus,
  IconSearch,
  IconTrash,
  IconUpload,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import {
  useConfirmMemory,
  useCreateMemory,
  useForgetEverything,
  useForgetMemory,
  useImportMemory,
  useMemoryItems,
  useMemorySearch,
  useProvenance,
  useResolveMemory,
  useUpdateMemory,
  type MemoryFilter,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { GiveFile } from "../../files/ChooseFile";
import { InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";
import { Select } from "../../Select";
import { Found } from "./Found";
import { Tidying } from "./Tidying";

type Item = Schemas["MemoryItem"];
const LAYERS = ["profile", "episodic", "semantic", "procedural"] as const;

export function statusColor(status: string) {
  return status === "confirmed" ? "accent" : status === "hypothesis" ? "yellow" : "gray";
}

export function Memories() {
  const t = useTranslations("memory");
  const [view, setView] = useState<"all" | "review">("all");
  const [layer, setLayer] = useState<string | null>(null);
  const filter: MemoryFilter = { layer: layer ?? undefined, review: view === "review" || undefined };
  const items = useMemoryItems(filter);
  const search = useMemorySearch();
  // Opened from the global search: start with its words, searched.
  const [query, setQuery] = useState(() => useUi.getState().memoryQuery ?? "");
  useEffect(() => {
    const q = useUi.getState().memoryQuery;
    if (!q) return;
    useUi.getState().setMemoryQuery(null);
    if (q.trim().length >= 2) search.mutate(q.trim());
    // Once, when the tab opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [why, setWhy] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);

  return (
    <div className="flex flex-col gap-4">
      <Found />
      <Tidying />
      <Card
        id="memories-title"
        title={t("memories.title")}
        intro={t("memories.intro")}
        actions={
          <>
            <ExportImport />
            <Button
              data-guide="memory.add"
              size="compact-sm"
              leftSection={<IconPlus size={14} aria-hidden="true" />}
              onClick={() => setAdding(true)}
            >
              {t("add.title")}
            </Button>
          </>
        }
      >
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (query.trim().length >= 2) search.mutate(query.trim());
          }}
        >
          <TextInput
            className="words"
            size="xs"
            label={t("memories.search")}
            placeholder={t("memories.searchPlaceholder")}
            value={query}
            onChange={(e) => {
              setQuery(e.currentTarget.value);
              if (!e.currentTarget.value) search.reset();
            }}
          />
          <Button
            type="submit"
            size="xs"
            variant="default"
            leftSection={<IconSearch size={14} />}
            loading={search.isPending}
          >
            {t("memories.searchButton")}
          </Button>
        </form>
        {search.data && <SearchResults hits={search.data.hits} onWhy={setWhy} />}
        <div className="flex flex-wrap items-center gap-2">
          <SegmentedControl
            data-views
            size="xs"
            value={view}
            onChange={(v) => setView(v as "all" | "review")}
            data={[
              { value: "all", label: t("memories.all") },
              { value: "review", label: t("memories.review") },
            ]}
          />
          <Select
            size="xs"
            className="w-44"
            aria-label={t("memories.layer")}
            placeholder={t("memories.allLayers")}
            clearable
            value={layer}
            onChange={setLayer}
            data={LAYERS.map((l) => ({ value: l, label: t(`layers.${l}`) }))}
          />
        </div>
        {!items.data ? (
          <ListSkeleton />
        ) : items.data.length === 0 ? (
          <Empty>{view === "review" ? t("memories.nothingToReview") : t("memories.none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {items.data.map((m) => (
              <MemoryRow key={m.id} item={m} onWhy={() => setWhy(m.id)} />
            ))}
          </ul>
        )}
      </Card>
      <DangerZone />
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add.title")}>
        <AddMemory onDone={() => setAdding(false)} />
      </FormModal>
      <WhyModal id={why} onClose={() => setWhy(null)} />
    </div>
  );
}

function SearchResults({ hits, onWhy }: { hits: Schemas["Hit"][]; onWhy: (id: string) => void }) {
  const t = useTranslations("memory");
  if (hits.length === 0) return <Empty>{t("memories.noResults")}</Empty>;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("memories.results")}>
      {hits.map((h) => (
        <li
          key={`${h.kind}-${h.id}`}
          className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2"
        >
          <div className="min-w-0 flex-1">
            <p className="m-0 text-sm">{h.content}</p>
            <p className="m-0 mt-1 text-[11px] text-muted">
              {h.kind === "chunk"
                ? t("memories.fromDocument", { title: h.citation.source_title ?? "—" })
                : t(`statuses.${h.status}`)}
              {h.citation.heading ? ` · ${h.citation.heading}` : ""}
            </p>
          </div>
          {h.kind === "memory" && (
            <Tooltip label={t("memories.why")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={t("memories.why")}
                onClick={() => onWhy(h.id)}
              >
                <IconInfoCircle size={16} />
              </ActionIcon>
            </Tooltip>
          )}
        </li>
      ))}
    </ul>
  );
}

function MemoryRow({ item, onWhy }: { item: Item; onWhy: () => void }) {
  const t = useTranslations("memory");
  const format = useFormatter();
  const confirm = useConfirmMemory();
  const sure = useSure();
  const forget = useForgetMemory();
  const resolve = useResolveMemory();
  const update = useUpdateMemory();
  const notify = useNotify();
  const [editing, setEditing] = useState<string | null>(null);
  const errs = fieldErrors(update.error, useTranslations());

  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-start gap-x-3 gap-y-1">
        <div className="words">
          {editing === null ? (
            <p className="m-0 text-sm">{item.content}</p>
          ) : (
            <form
              className="flex flex-col gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                update.mutate(
                  { id: item.id, content: editing },
                  { onSuccess: () => setEditing(null), onError: notify.error },
                );
              }}
            >
              <Textarea
                size="xs"
                autosize
                minRows={2}
                aria-label={t("memories.content")}
                value={editing}
                error={errs.content}
                onChange={(e) => setEditing(e.currentTarget.value)}
              />
              <div className="flex gap-2">
                <Button type="submit" size="compact-sm" loading={update.isPending}>
                  {t("actions.save")}
                </Button>
                <Button size="compact-sm" variant="default" onClick={() => setEditing(null)}>
                  {t("actions.cancel")}
                </Button>
              </div>
            </form>
          )}
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
            <InfoBadge
              info={t(`statusesInfo.${item.status}`)}
              size="xs"
              variant="light"
              color={statusColor(item.status)}
            >
              {t(`statuses.${item.status}`)}
            </InfoBadge>
            <span>{t(`layers.${item.layer}`)}</span>
            <span aria-hidden="true">·</span>
            <span>{t(`authors.${item.author}`)}</span>
            <span aria-hidden="true">·</span>
            <span>{format.dateTime(new Date(item.observed_at), { dateStyle: "medium" })}</span>
            {item.version > 1 && <span>· {t("memories.version", { n: item.version })}</span>}
            {item.shared && (
              <InfoBadge info={t("memories.sharedInfo")} size="xs" variant="outline" color="gray">
                {t("memories.shared")}
              </InfoBadge>
            )}
          </div>
        </div>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Tooltip label={t("memories.why")}>
            <ActionIcon variant="subtle" color="gray" aria-label={t("memories.why")} onClick={onWhy}>
              <IconInfoCircle size={16} />
            </ActionIcon>
          </Tooltip>
          {item.owned && (
            <>
              {item.status !== "confirmed" && !item.conflicts_with && (
                <Tooltip label={t("actions.confirm")}>
                  <ActionIcon
                    variant="subtle"
                    color="accent"
                    aria-label={t("actions.confirm")}
                    loading={confirm.isPending}
                    onClick={() => confirm.mutate(item.id, { onError: notify.error })}
                  >
                    <IconCheck size={16} />
                  </ActionIcon>
                </Tooltip>
              )}
              <Tooltip label={t("actions.edit")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("actions.edit")}
                  onClick={() => setEditing(item.content)}
                >
                  <IconPencil size={16} />
                </ActionIcon>
              </Tooltip>
              <Tooltip label={t("actions.forget")}>
                <ActionIcon
                  variant="subtle"
                  color="red"
                  aria-label={t("actions.forget")}
                  loading={forget.isPending}
                  onClick={() =>
                    void sure("memory", {}, () => forget.mutate(item.id, { onError: notify.error }))
                  }
                >
                  <IconTrash size={16} />
                </ActionIcon>
              </Tooltip>
            </>
          )}
        </div>
      </div>
      {item.conflicts_with && item.owned && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-bg px-3 py-2 text-xs">
          <span className="text-muted">{t("memories.conflict")}</span>
          <Button
            size="compact-xs"
            loading={resolve.isPending}
            onClick={() => resolve.mutate({ id: item.id, keep_new: true }, { onError: notify.error })}
          >
            {t("memories.keepThis")}
          </Button>
          <Button
            size="compact-xs"
            variant="default"
            loading={resolve.isPending}
            onClick={() => resolve.mutate({ id: item.id, keep_new: false }, { onError: notify.error })}
          >
            {t("memories.keepOld")}
          </Button>
        </div>
      )}
    </li>
  );
}

function WhyModal({ id, onClose }: { id: string | null; onClose: () => void }) {
  const t = useTranslations("memory");
  const tc = useTranslations("common");
  const format = useFormatter();
  const data = useProvenance(id);
  const p = data.data?.provenance;
  return (
    <Modal
      opened={!!id}
      onClose={onClose}
      title={t("why.title")}
      centered
      size="lg"
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      {!p ? (
        <ListSkeleton />
      ) : (
        <div className="flex flex-col gap-4 text-sm">
          <p className="m-0">{p.item.content}</p>
          <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-xs">
            <dt className="text-muted">{t("why.status")}</dt>
            <dd className="m-0">{t(`statuses.${p.item.status}`)}</dd>
            <dt className="text-muted">{t("why.author")}</dt>
            <dd className="m-0">{t(`authors.${p.item.author}`)}</dd>
            <dt className="text-muted">{t("why.observed")}</dt>
            <dd className="m-0">
              {format.dateTime(new Date(p.item.observed_at), { dateStyle: "medium", timeStyle: "short" })}
            </dd>
            {p.item.last_used_at && (
              <>
                <dt className="text-muted">{t("why.lastUsed")}</dt>
                <dd className="m-0">
                  {format.dateTime(new Date(p.item.last_used_at), {
                    dateStyle: "medium",
                    timeStyle: "short",
                  })}
                </dd>
              </>
            )}
            {p.entities.length > 0 && (
              <>
                <dt className="text-muted">{t("why.about")}</dt>
                <dd className="m-0">{p.entities.map((e) => e.name).join(", ")}</dd>
              </>
            )}
          </dl>
          {p.message && (
            <blockquote className="m-0 rounded-xl border border-line bg-bg px-3 py-2 text-xs">
              <span className="mb-1 block text-muted">{t("why.fromMessage")}</span>
              {p.message.excerpt}
            </blockquote>
          )}
          {p.source && (
            <blockquote className="m-0 rounded-xl border border-line bg-bg px-3 py-2 text-xs">
              <span className="mb-1 block text-muted">
                {t("why.fromDocument", { title: p.source.title })}
              </span>
              {p.chunk?.excerpt}
            </blockquote>
          )}
          {data.data && data.data.versions.length > 1 && (
            <div className="flex flex-col gap-2">
              <h4 className="m-0 text-xs font-semibold">{t("why.history")}</h4>
              <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-xs">
                {data.data.versions.map((v) => (
                  <li key={v.id} className={v.superseded_at ? "text-muted line-through" : ""}>
                    {v.content}
                  </li>
                ))}
              </ol>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}

function AddMemory({ onDone }: { onDone: () => void }) {
  const t = useTranslations("memory");
  const create = useCreateMemory();
  const notify = useNotify();
  const errs = fieldErrors(create.error, useTranslations());
  const [content, setContent] = useState("");
  const [layer, setLayer] = useState<string>("semantic");
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">{t("add.intro")}</p>
      <form
        className="flex flex-col gap-3"
        aria-label={t("add.title")}
        onSubmit={(e) => {
          e.preventDefault();
          create.mutate(
            { content: content.trim(), layer },
            {
              onError: notify.error,
              onSuccess: (r) => {
                notify.saved(t(`outcomes.${r.outcome}`));
                onDone();
              },
            },
          );
        }}
      >
        <Textarea
          data-autofocus
          autosize
          minRows={2}
          label={t("add.content")}
          placeholder={t("add.placeholder")}
          value={content}
          error={errs.content}
          onChange={(e) => setContent(e.currentTarget.value)}
        />
        <Select
          label={t("memories.layer")}
          value={layer}
          allowDeselect={false}
          onChange={(v) => setLayer(v ?? "semantic")}
          data={LAYERS.map((l) => ({ value: l, label: t(`layers.${l}`) }))}
        />
        <FormActions onCancel={onDone}>
          <SubmitButton
            disabled={content.trim().length < 3}
            reason={t("add.needs")}
            loading={create.isPending}
          >
            {t("add.submit")}
          </SubmitButton>
        </FormActions>
      </form>
    </div>
  );
}

function ExportImport() {
  const t = useTranslations("memory");
  const imp = useImportMemory();
  const notify = useNotify();
  return (
    <>
      <Button
        component="a"
        href="/api/v1/memory/export"
        size="compact-sm"
        variant="default"
        leftSection={<IconDownload size={14} />}
      >
        {t("export")}
      </Button>
      <GiveFile
        accept="application/json"
        onChange={async (file) => {
          if (!file) return;
          try {
            const data: unknown = JSON.parse(await file.text());
            imp.mutate(data, {
              onError: notify.error,
              onSuccess: (r) => notify.saved(t("imported", { count: r.items })),
            });
          } catch {
            notify.error(new Error(t("importInvalid")));
          }
        }}
      >
        {(props) => (
          <Button
            {...props}
            size="compact-sm"
            variant="default"
            leftSection={<IconUpload size={14} />}
            loading={imp.isPending}
          >
            {t("import")}
          </Button>
        )}
      </GiveFile>
    </>
  );
}

function DangerZone() {
  const t = useTranslations("memory");
  const [open, setOpen] = useState(false);
  return (
    <Card
      id="forget-all-title"
      title={t("forgetAll.title")}
      intro={t("forgetAll.intro")}
      actions={
        <Button size="compact-sm" variant="light" color="red" onClick={() => setOpen(true)}>
          {t("forgetAll.button")}
        </Button>
      }
    >
      <FormModal opened={open} onClose={() => setOpen(false)} title={t("forgetAll.title")}>
        <ForgetAll onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

function ForgetAll({ onDone }: { onDone: () => void }) {
  const t = useTranslations("memory");
  const forgetAll = useForgetEverything();
  const notify = useNotify();
  const [typed, setTyped] = useState("");
  const phrase = t("forgetAll.phrase");
  const ready = typed.trim().toLowerCase() === phrase.toLowerCase();
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("forgetAll.title")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!ready) return;
        forgetAll.mutate(undefined, {
          onError: notify.error,
          onSuccess: () => {
            notify.saved(t("forgetAll.done"));
            onDone();
          },
        });
      }}
    >
      <p className="m-0 text-sm text-muted">{t("forgetAll.intro")}</p>
      <TextInput
        data-autofocus
        label={t("forgetAll.type", { phrase })}
        value={typed}
        autoComplete="off"
        onChange={(e) => setTyped(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton
          color="red"
          disabled={!ready}
          reason={t("forgetAll.needs", { phrase })}
          loading={forgetAll.isPending}
        >
          {t("forgetAll.button")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
