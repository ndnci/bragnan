"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconBrandGithub, IconExternalLink, IconUpload } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { DisabledReason, InfoBadge, Explained } from "@/components/Explain";
import {
  useDraftGithub,
  useGithub,
  useGithubBranches,
  useGithubRepositories,
  useLinkDraftGithub,
  usePushDraftGithub,
  useUnlinkDraftGithub,
  type AppDraftDetail,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { Card, useNotify } from "../ui";
import { Select } from "../../Select";

const STATES = { ok: "teal", diverged: "yellow", failed: "red" } as const;
const ERRORS = ["secrets", "needs_reconnect", "not_connected", "not_configured", "forbidden", "not_found"];

/** A draft kept in a GitHub repository (ADR-0078): each revision becomes one commit. */
export function DraftGithub({ draft: d }: { draft: AppDraftDetail }) {
  const t = useTranslations("github.draft");
  const status = useGithub();
  const connected = !!status.data?.account && status.data.account.status === "active";
  const link = useDraftGithub(d.id, connected);
  const openSettings = useUi((s) => s.openSettings);
  if (!status.data) return null;

  const reason = !status.data.app
    ? t("notSetUp")
    : !status.data.account
      ? t("notConnected")
      : !connected
        ? t("reconnect")
        : null;
  if (reason)
    return (
      <Card id="draft-github" title={t("title")} intro={t("intro")}>
        <div className="flex flex-wrap items-center gap-2">
          <DisabledReason reason={status.data.app ? null : reason}>
            <Button
              size="compact-sm"
              variant="default"
              disabled={!status.data.app}
              leftSection={<IconBrandGithub size={14} aria-hidden="true" />}
              onClick={() => openSettings("github")}
            >
              {t("connect")}
            </Button>
          </DisabledReason>
          <span className="text-xs text-muted">{reason}</span>
        </div>
      </Card>
    );
  if (!link.data) return null;
  return link.data.link ? (
    <Linked draft={d} />
  ) : (
    <Card id="draft-github" title={t("title")} intro={t("intro")}>
      <LinkForm draft={d} />
    </Card>
  );
}

function LinkForm({ draft: d }: { draft: AppDraftDetail }) {
  const t = useTranslations("github.draft");
  const notify = useNotify();
  const repos = useGithubRepositories(true);
  const linkDraft = useLinkDraftGithub(d.id);
  const [repository, setRepository] = useState<string | null>(null);
  const [branch, setBranch] = useState("");
  const branches = useGithubBranches(repository);
  const writable = (repos.data ?? []).filter((r) => r.can_push);
  const chosen = writable.find((r) => r.full_name === repository);
  const blocked = d.secret_lines.length > 0 ? t("holdsSecrets") : !repository ? t("chooseFirst") : null;
  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          size="xs"
          label={t("repository")}
          placeholder={t("repositoryPlaceholder")}
          data={writable.map((r) => ({ value: r.full_name, label: r.full_name }))}
          value={repository}
          onChange={(r) => {
            setRepository(r);
            setBranch("");
          }}
          nothingFoundMessage={t("noRepository")}
          description={repos.data && writable.length === 0 ? t("noRepository") : undefined}
        />
        <Select
          size="xs"
          label={t("branch")}
          placeholder={chosen?.default_branch ?? "main"}
          description={t("branchHelp")}
          data={(branches.data ?? []).map((b) => ({ value: b, label: b }))}
          creatable
          clearable
          nothingFoundMessage={repository ? undefined : t("chooseFirst")}
          value={branch || null}
          onChange={(b) => setBranch(b ?? "")}
        />
      </div>
      <p className="m-0 text-xs text-muted">{t("emptyRepository")}</p>
      <DisabledReason reason={blocked} className="inline-flex self-start">
        <Button
          size="compact-sm"
          disabled={blocked !== null}
          loading={linkDraft.isPending}
          leftSection={<IconUpload size={14} aria-hidden="true" />}
          onClick={() =>
            linkDraft.mutate(
              { repository: repository!, branch: branch.trim() || null },
              {
                onSuccess: (l) =>
                  l.state === "ok"
                    ? notify.saved(t("stored", { repository: l.repository }))
                    : notify.warn(t(`state.${l.state}`)),
                onError: notify.error,
              },
            )
          }
        >
          {t("store")}
        </Button>
      </DisabledReason>
    </div>
  );
}

function Linked({ draft: d }: { draft: AppDraftDetail }) {
  const tips = useTranslations("tips");
  const t = useTranslations("github.draft");
  const notify = useNotify();
  const ago = useRelativeTime();
  const { data } = useDraftGithub(d.id);
  const push = usePushDraftGithub(d.id);
  const unlink = useUnlinkDraftGithub(d.id);
  const l = data?.link;
  if (!l) return null;
  const state = l.state === "diverged" || l.state === "failed" ? l.state : "ok";
  const behind = l.pushed_revision !== d.revision;
  const error = l.error && ERRORS.includes(l.error) ? t(`errors.${l.error}`) : t("errors.other");
  const pushNow = (anyway: boolean) =>
    push.mutate(anyway, {
      onSuccess: (r) => (r.state === "ok" ? notify.saved(t("pushed")) : notify.warn(t(`state.${r.state}`))),
      onError: notify.error,
    });
  return (
    <Card
      id="draft-github"
      title={t("title")}
      intro={t("linkedIntro")}
      actions={
        <InfoBadge info={t(`stateInfo.${state}`)} variant="dot" color={STATES[state]}>
          {t(`state.${state}`)}
        </InfoBadge>
      }
    >
      <div className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
        <IconBrandGithub size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        <div className="min-w-[12rem] flex-1">
          <b className="block truncate text-[13px] font-medium">
            {l.repository} · {l.branch}
          </b>
          <small className="block text-[11px] text-muted">
            {l.pushed_revision != null && l.pushed_at
              ? t("pushedLine", { revision: l.pushed_revision, date: ago(l.pushed_at) })
              : t("notPushed")}
            {behind && ` · ${t("behind", { revision: d.revision })}`}
          </small>
        </div>
        <Button
          size="xs"
          variant="default"
          component="a"
          href={l.html_url}
          target="_blank"
          rel="noopener noreferrer"
          leftSection={<IconExternalLink size={14} aria-hidden="true" />}
        >
          {t("open")}
        </Button>
      </div>
      {state === "failed" && <Alert color="red">{error}</Alert>}
      {state === "diverged" && <Alert color="yellow">{t("divergedHelp", { branch: l.branch })}</Alert>}
      <div className="flex flex-wrap gap-2">
        {state === "diverged" ? (
          <Explained info={tips("draft.anyway")}>
            <Button
              size="compact-sm"
              color="yellow"
              loading={push.isPending}
              onClick={async () => {
                const asked = {
                  message: t("anywayConfirm", { branch: l.branch }),
                  confirmLabel: t("anyway"),
                };
                if (await confirmAction(asked)) pushNow(true);
              }}
            >
              {t("anyway")}
            </Button>
          </Explained>
        ) : (
          <DisabledReason
            info={tips("draft.push")}
            reason={behind || state === "failed" ? null : t("upToDate")}
          >
            <Button
              size="compact-sm"
              variant="default"
              disabled={!behind && state !== "failed"}
              loading={push.isPending}
              leftSection={<IconUpload size={14} aria-hidden="true" />}
              onClick={() => pushNow(false)}
            >
              {t("push")}
            </Button>
          </DisabledReason>
        )}
        <Button
          size="compact-sm"
          variant="subtle"
          color="red"
          loading={unlink.isPending}
          onClick={async () => {
            const asked = {
              message: t("stopConfirm", { repository: l.repository }),
              confirmLabel: t("stop"),
            };
            if (!(await confirmAction(asked))) return;
            unlink.mutate(undefined, { onSuccess: () => notify.saved(t("stopped")), onError: notify.error });
          }}
        >
          {t("stop")}
        </Button>
      </div>
    </Card>
  );
}
