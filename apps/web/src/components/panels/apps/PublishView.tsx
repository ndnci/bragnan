"use client";

import { Alert, Button, CopyButton, FileButton, Modal, Textarea, TextInput } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconCopy, IconUpload } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason } from "@/components/Explain";
import {
  submissionFileUrl,
  useRegistryInfo,
  useRegistrySubmission,
  useRegistrySubmissions,
  useReviewSubmission,
  useSubmitApp,
  useUnpublishSubmission,
  useWithdrawSubmission,
  type RegistrySubmission,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, ListSkeleton, PanelSkeleton, useNotify } from "../ui";
import { describePermission, localized } from "./text";

const STATUS_COLOR: Record<string, string> = {
  pending: "yellow",
  published: "green",
  rejected: "red",
  withdrawn: "gray",
  unpublished: "red",
};

/**
 * Publish (PL-006): send an app to the registry this instance serves, follow its review, and for
 * administrators review what others sent. Only approved versions enter the signed index.
 */
export function PublishView() {
  const t = useTranslations("registry");
  const info = useRegistryInfo();
  const focus = useUi((s) => s.focusSubmission);
  const setFocus = useUi((s) => s.setFocusSubmission);

  if (!info.data) return <PanelSkeleton rows={3} />;
  if (!info.data.serving)
    return (
      <Card id="registry-off" title={t("off.title")} intro={t("off.intro")}>
        <p className="m-0 text-sm">{t("off.submitElsewhere")}</p>
        <pre className="m-0 overflow-x-auto rounded-lg border border-line bg-bg p-3 text-xs">
          bragnan app submit weather.bragnan --registry https://… --token-file token.txt
        </pre>
        <p className="m-0 text-sm text-muted">{t("off.serve")}</p>
      </Card>
    );
  if (focus)
    return <SubmissionDetails id={focus} reviewer={info.data.reviewer} onBack={() => setFocus(null)} />;
  return (
    <div className="flex flex-col gap-4">
      <RegistryCard />
      <SubmitCard />
      <Submissions mine />
      {info.data.reviewer && <Submissions mine={false} />}
    </div>
  );
}

function RegistryCard() {
  const t = useTranslations("registry");
  const info = useRegistryInfo().data;
  if (!info?.serving) return null;
  const line = `${info.index_url ?? ""}|${info.public_key ?? ""}`;
  return (
    <Card id="registry-info" title={info.name ?? t("title")} intro={t("intro")}>
      <p className="m-0 text-sm">
        {t("counts", { published: info.published ?? 0, serial: info.serial ?? 0 })}
        {info.reviewer && info.pending ? ` · ${t("pendingCount", { n: info.pending })}` : ""}
      </p>
      <div className="flex flex-col gap-1">
        <span className="text-xs text-muted">{t("configure")}</span>
        <div className="flex items-center gap-2">
          <code className="min-w-0 flex-1 truncate rounded-lg border border-line bg-bg px-2 py-1 text-xs">
            BRAGNAN_APP_REGISTRIES={line}
          </code>
          <CopyButton value={line}>
            {({ copied, copy }) => (
              <Button
                variant="default"
                size="compact-sm"
                onClick={copy}
                leftSection={
                  copied ? (
                    <IconCheck size={14} aria-hidden="true" />
                  ) : (
                    <IconCopy size={14} aria-hidden="true" />
                  )
                }
              >
                {copied ? t("copied") : t("copy")}
              </Button>
            )}
          </CopyButton>
        </div>
      </div>
    </Card>
  );
}

function SubmitCard() {
  const t = useTranslations("registry.submit");
  const [open, setOpen] = useState(false);
  return (
    <Card
      id="registry-submit"
      title={t("title")}
      intro={t("intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconUpload size={14} aria-hidden="true" />}
          onClick={() => setOpen(true)}
        >
          {t("title")}
        </Button>
      }
    >
      <FormModal opened={open} onClose={() => setOpen(false)} title={t("title")}>
        <SubmitForm onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

function SubmitForm({ onDone }: { onDone: () => void }) {
  const t = useTranslations("registry.submit");
  const notify = useNotify();
  const submit = useSubmitApp();
  const setFocus = useUi((s) => s.setFocusSubmission);
  const [file, setFile] = useState<File | null>(null);
  const [notes, setNotes] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("title")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!file) return;
        submit.mutate(
          { file, notes },
          {
            onSuccess: (s) => {
              notify.saved(s.status === "pending" ? t("sent") : t("checksFailed"));
              onDone();
              setFocus(s.id);
            },
            onError: notify.error,
          },
        );
      }}
    >
      <div className="flex flex-wrap items-center gap-2">
        <FileButton accept=".bragnan,application/zip,application/octet-stream" onChange={setFile}>
          {(props) => (
            <Button
              {...props}
              variant="default"
              size="compact-sm"
              leftSection={<IconUpload size={14} aria-hidden="true" />}
            >
              {t("choose")}
            </Button>
          )}
        </FileButton>
        <span className="text-sm text-muted">{file ? file.name : t("none")}</span>
      </div>
      <Textarea
        label={t("notes")}
        description={t("notesHint")}
        value={notes}
        maxLength={4000}
        autosize
        minRows={2}
        onChange={(e) => setNotes(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!file} reason={t("needs")} loading={submit.isPending}>
          {t("send")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Submissions({ mine }: { mine: boolean }) {
  const t = useTranslations("registry");
  const list = useRegistrySubmissions(true, !mine);
  const setFocus = useUi((s) => s.setFocusSubmission);
  const items = (list.data ?? []).filter((s) =>
    mine ? s.mine : s.status === "pending" || s.status === "published",
  );
  const title = mine ? t("mine.title") : t("review.title");
  return (
    <Card
      id={mine ? "registry-mine" : "registry-review"}
      title={title}
      intro={mine ? t("mine.intro") : t("review.intro")}
    >
      {!list.data ? (
        <ListSkeleton rows={2} />
      ) : items.length === 0 ? (
        <Empty>{mine ? t("mine.empty") : t("review.empty")}</Empty>
      ) : (
        <SubmissionList items={items} label={title} onOpen={setFocus} showSubmitter={!mine} />
      )}
    </Card>
  );
}

function SubmissionList({
  items,
  label,
  onOpen,
  showSubmitter,
}: {
  items: RegistrySubmission[];
  label: string;
  onOpen: (id: string) => void;
  showSubmitter: boolean;
}) {
  const t = useTranslations("registry");
  const locale = useLocale();
  const format = useFormatter();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {items.map((s) => (
        <li key={s.id}>
          <button
            type="button"
            onClick={() => onOpen(s.id)}
            className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-left"
          >
            <span className="min-w-0 flex-1">
              <span className="block text-sm">
                {localized(s.name, locale)} {s.version}
              </span>
              <span className="block truncate text-xs text-muted">
                {showSubmitter && s.submitter ? `${s.submitter} · ` : ""}
                {format.dateTime(new Date(s.created_at), { dateStyle: "medium", timeStyle: "short" })}
              </span>
            </span>
            <InfoBadge
              info={t(`statusInfo.${s.status}`)}
              size="xs"
              variant="light"
              color={STATUS_COLOR[s.status] ?? "gray"}
            >
              {t(`status.${s.status}`)}
            </InfoBadge>
          </button>
        </li>
      ))}
    </ul>
  );
}

function SubmissionDetails({ id, reviewer, onBack }: { id: string; reviewer: boolean; onBack: () => void }) {
  const t = useTranslations("registry");
  const ta = useTranslations("apps");
  const tc = useTranslations("common");
  const locale = useLocale();
  const format = useFormatter();
  const notify = useNotify();
  const detail = useRegistrySubmission(id);
  const review = useReviewSubmission();
  const unpublish = useUnpublishSubmission();
  const withdraw = useWithdrawSubmission();
  const [ask, setAsk] = useState<"reject" | "unpublish" | null>(null);
  const [reason, setReason] = useState("");

  const back = (
    <Button
      variant="subtle"
      size="compact-sm"
      leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
      onClick={onBack}
      className="self-start"
    >
      {t("back")}
    </Button>
  );
  if (detail.isError)
    return (
      <div className="flex flex-col gap-4">
        {back}
        <Empty>{t("gone")}</Empty>
      </div>
    );
  if (!detail.data)
    return (
      <div className="flex flex-col gap-4">
        {back}
        <PanelSkeleton rows={4} />
      </div>
    );
  const { submission: s, files, previous_version, new_permissions } = detail.data;
  const name = localized(s.name, locale);
  const failed = s.checks.some((c) => c.status === "fail");

  return (
    <div className="flex flex-col gap-4">
      {back}
      <Card
        id="submission"
        title={`${name} ${s.version}`}
        intro={localized(s.description, locale)}
        actions={
          <InfoBadge
            info={t(`statusInfo.${s.status}`)}
            variant="light"
            color={STATUS_COLOR[s.status] ?? "gray"}
          >
            {t(`status.${s.status}`)}
          </InfoBadge>
        }
      >
        <p className="m-0 text-sm text-muted">
          {[
            s.app_id,
            s.author,
            s.license,
            s.submitter,
            format.dateTime(new Date(s.created_at), { dateStyle: "medium", timeStyle: "short" }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
        {s.reason && (
          <Alert
            color={s.status === "rejected" || s.status === "unpublished" ? "red" : "gray"}
            title={t("reasonTitle")}
          >
            {s.reason}
          </Alert>
        )}
        {s.notes && (
          <div>
            <h4 className="m-0 mb-1 text-xs font-semibold text-muted">{t("notesTitle")}</h4>
            <p className="m-0 whitespace-pre-wrap text-sm">{s.notes}</p>
          </div>
        )}
        <div className="flex flex-wrap gap-2">
          {reviewer && s.status === "pending" && (
            <>
              <DisabledReason reason={failed ? t("checksFailed") : null}>
                <Button
                  size="compact-sm"
                  color="green"
                  disabled={failed}
                  loading={review.isPending}
                  onClick={() =>
                    review.mutate(
                      { id, approve: true },
                      { onSuccess: () => notify.saved(t("publishedToast", { name })), onError: notify.error },
                    )
                  }
                >
                  {t("approve")}
                </Button>
              </DisabledReason>
              <Button size="compact-sm" variant="light" color="red" onClick={() => setAsk("reject")}>
                {t("reject")}
              </Button>
            </>
          )}
          {reviewer && s.status === "published" && (
            <Button size="compact-sm" variant="light" color="red" onClick={() => setAsk("unpublish")}>
              {t("unpublish")}
            </Button>
          )}
          {s.mine && s.status === "pending" && (
            <Button
              size="compact-sm"
              variant="default"
              loading={withdraw.isPending}
              onClick={() => withdraw.mutate(id, { onError: notify.error })}
            >
              {t("withdraw")}
            </Button>
          )}
        </div>
      </Card>

      <Card id="submission-checks" title={t("checks.title")} intro={t("checks.intro")}>
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("checks.title")}>
          {s.checks.map((c) => (
            <li
              key={c.code}
              className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <InfoBadge
                info={t(`checksInfo.${c.status}`)}
                size="xs"
                variant="light"
                className="mt-0.5 shrink-0"
                color={c.status === "pass" ? "green" : c.status === "warn" ? "yellow" : "red"}
              >
                {t(`checks.${c.status}`)}
              </InfoBadge>
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{t(`checks.codes.${c.code}`)}</span>
                <span className="block text-xs text-muted">{c.detail}</span>
              </span>
            </li>
          ))}
        </ul>
      </Card>

      <Card
        id="submission-permissions"
        title={t("permissionsTitle")}
        intro={
          previous_version ? t("permissionsSince", { version: previous_version }) : t("permissionsFirst")
        }
      >
        {s.permissions.length === 0 ? (
          <Empty>{t("noPermissions")}</Empty>
        ) : (
          <ul className="m-0 flex list-disc flex-col gap-1 pl-5 text-sm">
            {s.permissions.map((p) => (
              <li key={p}>
                {describePermission(p, ta, locale)}{" "}
                {new_permissions.includes(p) && previous_version && (
                  <InfoBadge info={t("newInfo")} size="xs" variant="light" color="yellow">
                    {t("newBadge")}
                  </InfoBadge>
                )}
              </li>
            ))}
          </ul>
        )}
        {s.tools.length > 0 && (
          <p className="m-0 text-sm text-muted">
            {t("tools", { list: s.tools.map((x) => localized(x.title, locale)).join(", ") })}
          </p>
        )}
      </Card>

      {s.screenshots.length > 0 && (
        <Card id="submission-screenshots" title={t("screenshots")}>
          <div className="flex flex-wrap gap-3">
            {s.screenshots.map((p) => (
              // eslint-disable-next-line @next/next/no-img-element
              <img
                key={p}
                src={submissionFileUrl(id, p)}
                alt={t("screenshotAlt", { name, path: p })}
                className="max-h-64 max-w-full rounded-lg border border-line"
              />
            ))}
          </div>
        </Card>
      )}

      <Card
        id="submission-files"
        title={t("files.title")}
        intro={t("files.intro", { checksum: s.checksum.slice(0, 16) })}
      >
        <ul className="m-0 flex list-none flex-col gap-1 p-0 text-xs" aria-label={t("files.title")}>
          {files.map((f) => {
            const readable = /\.(md|txt)$/i.test(f.path) || /(^|\/)(LICENSE|NOTICE)/.test(f.path);
            return (
              <li key={f.path} className="flex flex-wrap items-center gap-2">
                {readable ? (
                  <a
                    href={submissionFileUrl(id, f.path)}
                    target="_blank"
                    rel="noreferrer"
                    className="text-accent"
                  >
                    {f.path}
                  </a>
                ) : (
                  <span>{f.path}</span>
                )}
                <span className="text-muted">
                  {format.number(f.size / 1024, { maximumFractionDigits: 1 })} KB · {f.sha256.slice(0, 12)}
                </span>
              </li>
            );
          })}
        </ul>
      </Card>

      <Modal
        opened={ask !== null}
        onClose={() => setAsk(null)}
        title={ask === "reject" ? t("rejectTitle") : t("unpublishTitle")}
        centered
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            const r = reason.trim();
            if (!r) return;
            const done = {
              onSuccess: () => {
                setAsk(null);
                setReason("");
              },
              onError: notify.error,
            };
            if (ask === "reject") review.mutate({ id, approve: false, reason: r }, done);
            else unpublish.mutate({ id, reason: r }, done);
          }}
        >
          <p className="m-0 text-sm">{ask === "reject" ? t("rejectBody") : t("unpublishBody")}</p>
          <TextInput
            label={t("reason")}
            description={t("reasonHint")}
            value={reason}
            maxLength={1000}
            required
            onChange={(e) => setReason(e.currentTarget.value)}
          />
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => setAsk(null)}>
              {tc("cancel")}
            </Button>
            <SubmitButton
              color="red"
              disabled={!reason.trim()}
              loading={review.isPending || unpublish.isPending}
            >
              {ask === "reject" ? t("reject") : t("unpublish")}
            </SubmitButton>
          </div>
        </form>
      </Modal>
    </div>
  );
}
