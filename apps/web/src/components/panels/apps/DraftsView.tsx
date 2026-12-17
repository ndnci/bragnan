"use client";

import { Alert, Button, Checkbox, Modal, SegmentedControl, Textarea } from "@mantine/core";
import { IconArrowLeft, IconDownload, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, InfoBadge } from "@/components/Explain";
import {
  draftPackageUrl,
  draftScreenshotUrl,
  useAppDraft,
  useAppDrafts,
  useDeleteAppDraft,
  useInstallAppDraft,
  useSubmitAppDraft,
  type AppDraft,
  type AppDraftDetail,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { Card, Empty, ListSkeleton, PanelSkeleton, useNotify } from "../ui";
import { PermissionReview } from "./PermissionReview";

/**
 * Drafts (PL-007): apps the assistant wrote for the person. The assistant builds and tests them in
 * the sandbox; only the person installs one (for themselves) or sends one to the registry.
 */
export function DraftsView() {
  const focus = useUi((s) => s.focusDraft);
  const setFocus = useUi((s) => s.setFocusDraft);
  if (focus) return <DraftDetails id={focus} onBack={() => setFocus(null)} />;
  return <DraftList onOpen={setFocus} />;
}

function status(d: AppDraft): { key: string; color: string } {
  if (d.built) return { key: "built", color: "green" };
  if (d.build) return { key: "failed", color: "red" };
  return { key: "notBuilt", color: "gray" };
}

function DraftList({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("drafts");
  const drafts = useAppDrafts();
  const ago = useRelativeTime();
  if (!drafts.data) return <PanelSkeleton rows={2} />;
  return (
    <Card id="drafts" title={t("title")} intro={t("intro")}>
      {drafts.data.drafts.length === 0 ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {drafts.data.drafts.map((d) => {
            const s = status(d);
            return (
              <li key={d.id}>
                <button
                  type="button"
                  onClick={() => onOpen(d.id)}
                  className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-left"
                >
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm">{d.name ?? d.app_id ?? t("untitled")}</span>
                    <span className="block truncate text-xs text-muted">
                      {t("line", {
                        id: d.app_id ?? "—",
                        revision: d.revision,
                        when: ago(d.updated_at),
                      })}
                    </span>
                  </span>
                  <InfoBadge info={t(`statusInfo.${s.key}`)} size="xs" variant="light" color={s.color}>
                    {t(`status.${s.key}`)}
                  </InfoBadge>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

function DraftDetails({ id, onBack }: { id: string; onBack: () => void }) {
  const t = useTranslations("drafts");
  const tc = useTranslations("common");
  const draft = useAppDraft(id);
  const list = useAppDrafts();
  const notify = useNotify();
  const install = useInstallAppDraft();
  const remove = useDeleteAppDraft();
  const [reviewing, setReviewing] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [deleting, setDeleting] = useState(false);

  if (draft.isError)
    return (
      <div className="flex flex-col gap-4">
        <BackButton onBack={onBack} />
        <Empty>{t("gone")}</Empty>
      </div>
    );
  const d = draft.data;
  if (!d) return <PanelSkeleton rows={4} />;
  const name = d.name ?? d.app_id ?? t("untitled");
  const s = status(d);
  const registry = list.data?.registry ?? false;

  const shareBlocked = !d.built ? t("needsBuild") : d.secret_lines.length > 0 ? t("holdsSecrets") : null;

  return (
    <div className="flex flex-col gap-4">
      <BackButton onBack={onBack} />
      <Card
        id="draft-summary"
        title={name}
        intro={t("summaryIntro")}
        actions={
          <InfoBadge info={t(`statusInfo.${s.key}`)} variant="light" color={s.color}>
            {t(`status.${s.key}`)}
          </InfoBadge>
        }
      >
        <p className="m-0 text-sm">
          {t("detailLine", { id: d.app_id ?? "—", version: d.version ?? "", revision: d.revision })}
        </p>
        {d.manifest_problem && (
          <Alert color="yellow" title={t("manifestProblem")}>
            {d.manifest_problem}
          </Alert>
        )}
        {!d.built && <p className="m-0 text-xs text-muted">{t("askBuild")}</p>}
        <div className="flex flex-wrap items-center gap-2">
          <DisabledReason reason={d.built ? null : t("needsBuild")}>
            <Button size="compact-sm" disabled={!d.built} onClick={() => setReviewing(true)}>
              {t("install")}
            </Button>
          </DisabledReason>
          {registry && (
            <DisabledReason reason={shareBlocked}>
              <Button
                size="compact-sm"
                variant="default"
                disabled={shareBlocked !== null}
                onClick={() => setPublishing(true)}
              >
                {t("publish")}
              </Button>
            </DisabledReason>
          )}
          <DisabledReason reason={shareBlocked}>
            <Button
              size="compact-sm"
              variant="default"
              component="a"
              href={shareBlocked === null ? draftPackageUrl(d.id) : undefined}
              download
              disabled={shareBlocked !== null}
              leftSection={<IconDownload size={14} aria-hidden="true" />}
            >
              {t("download")}
            </Button>
          </DisabledReason>
          <Button
            size="compact-sm"
            variant="subtle"
            color="red"
            leftSection={<IconTrash size={14} aria-hidden="true" />}
            onClick={() => setDeleting(true)}
          >
            {t("delete")}
          </Button>
        </div>
        {d.secret_lines.length > 0 && (
          <Alert color="red" title={t("secrets.title")}>
            {t("secrets.body", { lines: d.secret_lines.join(", ") })}
          </Alert>
        )}
        {d.submission_id && <p className="m-0 text-xs text-muted">{t("submitted")}</p>}
      </Card>

      {d.build && <BuildCard draft={d} />}
      <FilesCard draft={d} />

      <PermissionReview
        opened={reviewing}
        title={t("reviewTitle", { name })}
        permissions={d.permissions}
        confirmLabel={t("install")}
        busy={install.isPending}
        onConfirm={() =>
          install.mutate(
            { id: d.id, accepted_permissions: d.permissions },
            {
              onSuccess: () => {
                setReviewing(false);
                notify.saved(t("installed", { name }));
              },
              onError: notify.error,
            },
          )
        }
        onClose={() => setReviewing(false)}
      />
      {publishing && <PublishModal draft={d} name={name} onClose={() => setPublishing(false)} />}
      <Modal
        opened={deleting}
        onClose={() => setDeleting(false)}
        title={t("deleteTitle", { name })}
        centered
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm">{t("deleteBody")}</p>
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => setDeleting(false)}>
              {tc("cancel")}
            </Button>
            <Button
              color="red"
              loading={remove.isPending}
              onClick={() =>
                remove.mutate(d.id, {
                  onSuccess: () => {
                    setDeleting(false);
                    onBack();
                  },
                  onError: notify.error,
                })
              }
            >
              {t("delete")}
            </Button>
          </div>
        </div>
      </Modal>
    </div>
  );
}

function BackButton({ onBack }: { onBack: () => void }) {
  const t = useTranslations("drafts");
  return (
    <Button
      variant="subtle"
      size="compact-sm"
      className="self-start"
      leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
      onClick={onBack}
    >
      {t("back")}
    </Button>
  );
}

function BuildCard({ draft }: { draft: AppDraftDetail }) {
  const t = useTranslations("drafts");
  const tr = useTranslations("registry");
  const ago = useRelativeTime();
  const b = draft.build;
  if (!b) return null;
  return (
    <Card id="draft-build" title={t("build.title")} intro={t("build.intro", { when: ago(b.at) })}>
      {b.status !== "passed" && (
        <Alert color="red" title={t(`build.failedAt.${b.stage}`)}>
          {t("build.failedHint")}
        </Alert>
      )}
      {b.tests && (
        <section className="flex flex-col gap-1" aria-label={t("build.tests")}>
          <span className="text-xs text-muted">{t("build.tests")}</span>
          <pre className="m-0 max-h-64 overflow-auto rounded-lg border border-line bg-surface p-3 text-xs">
            {b.tests}
          </pre>
        </section>
      )}
      {b.log && (
        <section className="flex flex-col gap-1" aria-label={t("build.log")}>
          <span className="text-xs text-muted">{t("build.log")}</span>
          <pre className="m-0 max-h-64 overflow-auto rounded-lg border border-line bg-surface p-3 text-xs">
            {b.log}
          </pre>
        </section>
      )}
      {b.screenshots.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {b.screenshots.map((p) => (
            // eslint-disable-next-line @next/next/no-img-element -- served by the API, behind the session
            <img
              key={p}
              src={draftScreenshotUrl(draft.id, p)}
              alt={t("build.screenshot", { name: p.replace(/^screenshots\//, "") })}
              className="max-h-56 rounded-lg border border-line"
            />
          ))}
        </div>
      )}
      {b.notes.map((n) => (
        <p key={n} className="m-0 text-xs text-muted">
          {n}
        </p>
      ))}
      {b.checks.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={tr("checks.title")}>
          {b.checks.map((c) => (
            <li
              key={c.code}
              className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <InfoBadge
                info={tr(`checksInfo.${c.status}`)}
                size="xs"
                variant="light"
                className="mt-0.5 shrink-0"
                color={c.status === "pass" ? "green" : c.status === "warn" ? "yellow" : "red"}
              >
                {tr(`checks.${c.status}`)}
              </InfoBadge>
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{tr(`checks.codes.${c.code}`)}</span>
                <span className="block text-xs text-muted">{c.detail}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function FilesCard({ draft }: { draft: AppDraftDetail }) {
  const t = useTranslations("drafts");
  const [path, setPath] = useState<string | null>(null);
  const files = draft.contents;
  const current =
    files.find((f) => f.path === path) ?? files.find((f) => f.path === "src/lib.rs") ?? files[0];
  return (
    <Card id="draft-files" title={t("files.title")} intro={t("files.intro")}>
      {files.length === 0 ? (
        <Empty>{t("files.empty")}</Empty>
      ) : (
        <>
          <SegmentedControl
            size="xs"
            value={current?.path ?? ""}
            onChange={setPath}
            data={files.map((f) => ({ value: f.path, label: f.path }))}
            className="self-start overflow-x-auto"
            aria-label={t("files.title")}
          />
          {current && (
            <pre
              className="m-0 max-h-96 overflow-auto rounded-lg border border-line bg-surface p-3 text-xs"
              aria-label={current.path}
            >
              {current.content}
            </pre>
          )}
        </>
      )}
    </Card>
  );
}

function PublishModal({
  draft,
  name,
  onClose,
}: {
  draft: AppDraftDetail;
  name: string;
  onClose: () => void;
}) {
  const t = useTranslations("drafts");
  const tc = useTranslations("common");
  const notify = useNotify();
  const submit = useSubmitAppDraft();
  const openSubmission = useUi((s) => s.openSubmission);
  const [notes, setNotes] = useState("");
  const [reviewed, setReviewed] = useState(false);
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("publishTitle", { name })}
      centered
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm">{t("publishIntro")}</p>
        <Textarea
          label={t("notes")}
          description={t("notesHint")}
          value={notes}
          onChange={(e) => setNotes(e.currentTarget.value)}
          maxLength={4000}
          autosize
          minRows={3}
        />
        <Checkbox
          checked={reviewed}
          onChange={(e) => setReviewed(e.currentTarget.checked)}
          label={t("reviewed", { files: draft.files.length })}
        />
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <DisabledReason reason={reviewed ? null : t("needsReviewed")}>
            <Button
              disabled={!reviewed}
              loading={submit.isPending}
              onClick={() =>
                submit.mutate(
                  { id: draft.id, notes },
                  {
                    onSuccess: (s) => {
                      onClose();
                      openSubmission(s.id);
                    },
                    onError: notify.error,
                  },
                )
              }
            >
              {t("publish")}
            </Button>
          </DisabledReason>
        </div>
      </div>
    </Modal>
  );
}
