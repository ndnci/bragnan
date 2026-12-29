"use client";

import { Button, Checkbox, Modal, Textarea } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowLeft, IconDownload, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, InfoBadge } from "@/components/Explain";
import {
  draftPackageUrl,
  draftScreenshotUrl,
  useAppDraft,
  useDeleteAppDraft,
  useInstallAppDraft,
  usePublishAppDraft,
  type AppDraft,
  type AppDraftDetail,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { LicenseSelect } from "../../LicenseSelect";
import { Select } from "../../Select";
import { DraftGithub } from "./DraftGithub";
import { DraftReview, reviewBlocks } from "./DraftReview";
import { PermissionReview } from "./PermissionReview";

/**
 * A draft (PL-007): an app the assistant wrote for the person. The assistant builds and tests it in
 * the sandbox; only the person installs it (for themselves) or sends it to the catalog.
 */
function status(d: AppDraft): { key: string; color: string } {
  if (d.built) return { key: "built", color: "green" };
  if (d.build) return { key: "failed", color: "red" };
  return { key: "notBuilt", color: "gray" };
}

export function DraftDetails({
  id,
  catalog,
  onBack,
  onGone,
}: {
  id: string;
  /** A catalog is set up: the draft can be published. */
  catalog: boolean;
  /** Shown as a Back button when the draft is opened on its own. */
  onBack?: () => void;
  /** After it was deleted. */
  onGone: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("drafts");
  const tc = useTranslations("common");
  const draft = useAppDraft(id);
  const notify = useNotify();
  const install = useInstallAppDraft();
  const remove = useDeleteAppDraft();
  const go = useUi((s) => s.go);
  const [reviewing, setReviewing] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [deleting, setDeleting] = useState(false);

  if (draft.isError)
    return (
      <div className="flex flex-col gap-4">
        {onBack && <BackButton onBack={onBack} />}
        <Empty>{t("gone")}</Empty>
      </div>
    );
  const d = draft.data;
  if (!d) return <PanelSkeleton rows={4} />;
  const name = d.name ?? d.app_id ?? t("untitled");
  const s = status(d);

  const shareBlocked = !d.built ? t("needsBuild") : d.secret_lines.length > 0 ? t("holdsSecrets") : null;

  return (
    <div className="flex flex-col gap-4">
      {onBack && <BackButton onBack={onBack} />}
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
          <DisabledReason info={tips("draft.install")} reason={d.built ? null : t("needsBuild")}>
            <Button size="compact-sm" disabled={!d.built} onClick={() => setReviewing(true)}>
              {t("install")}
            </Button>
          </DisabledReason>
          {catalog && (
            <DisabledReason info={tips("draft.publish")} reason={shareBlocked}>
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
          <DisabledReason info={tips("draft.download")} reason={shareBlocked}>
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
      </Card>

      <DraftGithub draft={d} />
      {d.build && <BuildCard draft={d} />}
      {catalog && d.built && (
        <Card id="draft-review" title={t("review.title")} intro={t("review.intro")}>
          <DraftReview draft={d} />
        </Card>
      )}
      <FilesCard draft={d} />

      <PermissionReview
        opened={reviewing}
        title={t("reviewTitle", { name })}
        version={{ tools: [], apis: d.apis }}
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
                // The page of an answer is there to be used at once.
                if (d.app_id && d.files.some((f) => f.path === "page.md"))
                  go({ panel: "apps", app: d.app_id, open: true });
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
                    onGone();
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
          <Select
            value={current?.path ?? null}
            onChange={setPath}
            allowDeselect={false}
            data={files.map((f) => ({ value: f.path, label: f.path }))}
            className="max-w-md"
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

export function PublishModal({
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
  const publish = usePublishAppDraft();
  const [notes, setNotes] = useState("");
  const [license, setLicense] = useState(draft.license ?? "");
  const [reviewed, setReviewed] = useState(false);
  const errs = fieldErrors(publish.error, useTranslations());
  const blocked = reviewBlocks(draft);
  const personal = !blocked && !!draft.review?.personal;
  const [kept, setKept] = useState(false);
  const off = blocked
    ? t(`review.blocked.${blocked}`)
    : personal && !kept
      ? t("review.personal.first")
      : reviewed
        ? null
        : t("needsReviewed");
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
        <section className="flex flex-col gap-2" aria-label={t("review.title")}>
          <span className="text-sm font-medium">{t("review.title")}</span>
          <span className="text-xs text-muted">{t("review.intro")}</span>
          <DraftReview draft={draft} />
          {personal && (
            <Checkbox
              checked={kept}
              onChange={(e) => setKept(e.currentTarget.checked)}
              label={t("review.personal.keep")}
              description={t("review.personal.keepHint")}
            />
          )}
        </section>
        <LicenseSelect
          label={t("license")}
          description={t("licenseHint")}
          value={license}
          error={errs.license}
          onChange={setLicense}
        />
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
          <DisabledReason reason={off}>
            <Button
              disabled={off !== null}
              loading={publish.isPending}
              onClick={() =>
                publish.mutate(
                  { id: draft.id, notes, license: license || null, keep_personal: personal && kept },
                  {
                    onSuccess: () => {
                      onClose();
                      notify.saved(t("publishSent", { name }));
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
