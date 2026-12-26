"use client";

import { ApiError, type Schemas } from "@bragnan/sdk";
import { Alert, Anchor, Breadcrumbs, Button, Checkbox } from "@mantine/core";
import { IconAlertTriangle, IconFolder, IconFolderPlus, IconRefresh, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  type Drive,
  useAddKeptFolder,
  useCheckKeptFolder,
  useContexts,
  useDriveItems,
  useDrives,
  useKeptFolders,
  useRemoveKeptFolder,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";

type Folder = Schemas["MemoryFolder"];

const WHY = ["needs_sign_in", "not_found", "unreachable", "forgetting"] as const;

type State = "stopped" | "trying" | "paused" | "reading" | "ready";

function stateOf(f: Folder): State {
  if (f.stopped) return "stopped";
  if (f.error === "forgetting") return "paused";
  if (f.error) return "trying";
  return f.waiting > 0 || !f.seen_at ? "reading" : "ready";
}

const COLORS: Record<State, string> = {
  stopped: "red",
  trying: "orange",
  paused: "gray",
  reading: "yellow",
  ready: "accent",
};

/** Folders of the person's drives whose documents are kept in the memory, and up to date (ADR-0190). */
export function KeptFolders() {
  const t = useTranslations("memory.folders");
  const folders = useKeptFolders();
  const [choosing, setChoosing] = useState(false);
  const list = folders.data?.folders ?? [];
  const on = folders.data?.on ?? false;
  // Off, and nothing was kept before: nothing to say.
  if (folders.data && !on && list.length === 0) return null;
  return (
    <Card
      id="folders-title"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason reason={folders.data && !on ? t("off") : null}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconFolderPlus size={14} aria-hidden="true" />}
            disabled={!on}
            onClick={() => setChoosing(true)}
          >
            {t("add")}
          </Button>
        </DisabledReason>
      }
    >
      {folders.data && !on && (
        <Alert color="yellow" icon={<IconAlertTriangle size={16} aria-hidden="true" />}>
          {t("off")}
        </Alert>
      )}
      {!folders.data ? (
        <ListSkeleton />
      ) : list.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {list.map((f) => (
            <FolderRow key={f.id} folder={f} on={on} />
          ))}
        </ul>
      )}
      <FormModal opened={choosing} onClose={() => setChoosing(false)} title={t("addTitle")} size="lg">
        <ChooseFolder kept={list} onDone={() => setChoosing(false)} />
      </FormModal>
    </Card>
  );
}

function FolderRow({ folder: f, on }: { folder: Folder; on: boolean }) {
  const t = useTranslations("memory.folders");
  const format = useFormatter();
  const notify = useNotify();
  const check = useCheckKeptFolder();
  const openSettings = useUi((s) => s.openSettings);
  const [removing, setRemoving] = useState(false);
  const state = stateOf(f);
  const why = WHY.find((w) => w === f.error) ?? "failed";
  const details = [
    f.drive && f.drive !== f.name ? f.drive : null,
    t("documents", { count: f.documents }),
    f.skipped > 0 ? t("skipped", { count: f.skipped }) : null,
    f.waiting > 0 ? t("waiting", { count: f.waiting }) : null,
    f.seen_at
      ? t("seen", { date: format.dateTime(new Date(f.seen_at), { dateStyle: "medium", timeStyle: "short" }) })
      : null,
  ].filter(Boolean);
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex items-start gap-3">
        <IconFolder size={18} className="mt-0.5 shrink-0 text-muted" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="m-0 truncate text-sm font-medium">{f.name}</p>
          <p className="m-0 mt-1 text-[11px] text-muted">{details.join(" · ")}</p>
        </div>
        <InfoBadge info={t(`statesInfo.${state}`)} size="xs" variant="light" color={COLORS[state]}>
          {t(`states.${state}`)}
        </InfoBadge>
      </div>
      {f.error && (
        <Alert
          color={f.stopped ? "red" : "yellow"}
          icon={<IconAlertTriangle size={16} aria-hidden="true" />}
          p="xs"
        >
          <p className="m-0 text-xs">{t(`why.${why}`)}</p>
          {f.error === "needs_sign_in" && (
            <Button size="compact-xs" variant="default" mt={6} onClick={() => openSettings("drives")}>
              {t("openDrives")}
            </Button>
          )}
        </Alert>
      )}
      {f.truncated && (
        <Alert color="yellow" icon={<IconAlertTriangle size={16} aria-hidden="true" />} p="xs">
          <p className="m-0 text-xs">{t("truncated")}</p>
        </Alert>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <DisabledReason reason={on ? null : t("off")}>
          <Button
            size="compact-xs"
            variant="default"
            leftSection={<IconRefresh size={13} aria-hidden="true" />}
            disabled={!on}
            loading={check.isPending}
            onClick={() =>
              check.mutate(f.id, { onError: notify.error, onSuccess: () => notify.saved(t("checking")) })
            }
          >
            {t("check")}
          </Button>
        </DisabledReason>
        <Button
          size="compact-xs"
          variant="subtle"
          color="red"
          leftSection={<IconTrash size={13} aria-hidden="true" />}
          onClick={() => setRemoving(true)}
        >
          {t("remove")}
        </Button>
      </div>
      <FormModal opened={removing} onClose={() => setRemoving(false)} title={t("removeTitle")}>
        <RemoveFolder folder={f} onDone={() => setRemoving(false)} />
      </FormModal>
    </li>
  );
}

function RemoveFolder({ folder: f, onDone }: { folder: Folder; onDone: () => void }) {
  const t = useTranslations("memory.folders");
  const notify = useNotify();
  const remove = useRemoveKeptFolder();
  const [forget, setForget] = useState(false);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("removeTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        remove.mutate(
          { id: f.id, forget },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved(t("removed"));
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm text-muted">{t("removeIntro", { name: f.name })}</p>
      <Checkbox
        color="accent"
        label={t("forget")}
        description={t("forgetHint")}
        checked={forget}
        onChange={(e) => setForget(e.currentTarget.checked)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton color="red" loading={remove.isPending}>
          {t("remove")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** A drive, then a folder in it. */
function ChooseFolder({ kept, onDone }: { kept: Folder[]; onDone: () => void }) {
  const t = useTranslations("memory.folders");
  const td = useTranslations("drives");
  const openSettings = useUi((s) => s.openSettings);
  const drives = useDrives();
  const list = drives.data?.drives ?? [];
  const [chosen, setChosen] = useState<string | null>(null);
  const drive = list.find((d) => d.id === chosen) ?? (list.length === 1 ? list[0] : undefined);
  if (!drives.data) return <ListSkeleton />;
  if (list.length === 0) {
    return (
      <div className="flex flex-col items-start gap-3">
        <p className="m-0 text-sm text-muted">{t("noDrive")}</p>
        <Button size="xs" onClick={() => openSettings("drives")}>
          {t("openDrives")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">{t("addIntro")}</p>
      <Select
        data-autofocus
        label={t("drive")}
        data={list.map((d) => ({ value: d.id, label: d.label, hint: td(`kinds.${d.kind}`) }))}
        value={drive?.id ?? null}
        onChange={setChosen}
        allowDeselect={false}
      />
      {drive && <Browse key={drive.id} drive={drive} kept={kept} onDone={onDone} />}
    </div>
  );
}

function Browse({ drive, kept, onDone }: { drive: Drive; kept: Folder[]; onDone: () => void }) {
  const t = useTranslations("memory.folders");
  const tb = useTranslations("drives.browser");
  const tc = useTranslations();
  const notify = useNotify();
  const add = useAddKeptFolder();
  const contexts = useContexts(false);
  const [trail, setTrail] = useState<{ id: string; name: string }[]>([]);
  const [context, setContext] = useState<string | null>(null);
  const folder = trail.at(-1)?.id ?? "";
  const items = useDriveItems(drive.id, folder);
  const folders = items.data?.entries.filter((e) => e.folder) ?? [];
  const files = (items.data?.entries.length ?? 0) - folders.length;
  const needsSignIn = items.error instanceof ApiError && items.error.status === 409;
  const already = kept.some((f) => f.drive_id === drive.id && f.folder === folder);
  const name = trail.at(-1)?.name ?? drive.label;
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("addTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(
          { drive_id: drive.id, folder, context_id: context },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved(t("added"));
              onDone();
            },
          },
        );
      }}
    >
      <nav aria-label={tb("path")}>
        <Breadcrumbs separator="›" separatorMargin={6} className="flex-wrap text-sm">
          <Anchor component="button" type="button" size="sm" onClick={() => setTrail([])}>
            {drive.label}
          </Anchor>
          {trail.map((c, i) => (
            <Anchor
              key={c.id}
              component="button"
              type="button"
              size="sm"
              onClick={() => setTrail(trail.slice(0, i + 1))}
            >
              {c.name}
            </Anchor>
          ))}
        </Breadcrumbs>
      </nav>
      <div className="max-h-64 min-h-24 overflow-y-auto rounded-xl border border-line">
        {items.isLoading ? (
          <div className="p-3">
            <ListSkeleton />
          </div>
        ) : items.error ? (
          <Alert color="red" icon={<IconAlertTriangle size={16} aria-hidden="true" />} m="xs">
            <p className="m-0 text-sm">{needsSignIn ? tb("needsSignIn") : errorMessage(items.error, tc)}</p>
          </Alert>
        ) : folders.length === 0 ? (
          <p className="m-0 px-3 py-3 text-sm text-muted">{t("noFolderInside")}</p>
        ) : (
          <ul className="m-0 flex list-none flex-col p-0" aria-label={name}>
            {folders.map((e) => (
              <li key={e.id} className="border-b border-line last:border-b-0">
                <button
                  type="button"
                  className="flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-start text-sm hover:bg-surface"
                  onClick={() => setTrail([...trail, { id: e.id, name: e.name }])}
                >
                  <IconFolder size={16} className="shrink-0 text-accent" aria-hidden="true" />
                  <span className="min-w-0 truncate">{e.name}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      {items.data && <p className="m-0 text-xs text-muted">{t("filesHere", { count: files })}</p>}
      {(contexts.data?.length ?? 0) > 0 && (
        <Select
          label={t("topic")}
          description={t("topicHint")}
          placeholder={t("noTopic")}
          data={contexts.data!.map((c) => ({ value: c.id, label: c.title }))}
          value={context}
          onChange={setContext}
          clearable
        />
      )}
      {folder === "" && (
        <Alert color="yellow" icon={<IconAlertTriangle size={16} aria-hidden="true" />}>
          {t("wholeDrive")}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <DisabledReason reason={already ? t("already") : null}>
          <SubmitButton disabled={!items.data || already} loading={add.isPending}>
            {t("keep", { name })}
          </SubmitButton>
        </DisabledReason>
      </FormActions>
    </form>
  );
}
