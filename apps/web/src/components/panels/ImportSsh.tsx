"use client";

import { Alert, Badge, Button, Checkbox, CopyButton, NumberInput, TextInput } from "@mantine/core";
import { IconAlertTriangle, IconCheck, IconCopy, IconFolder, IconKey, IconServer } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { assistantBrands } from "@/lib/brands";
import {
  useAgentImportHostKey,
  useAgentImportRemotes,
  useCancelAgentImportRemote,
  useCreateAgentImportRemote,
  useFetchAgentImportRemote,
  type AgentImportHostKey,
  type AgentImportRemote,
  type NewAgentImportRemote,
} from "@/lib/api";
import { ApiError } from "@bragnan/sdk";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { ServiceMark } from "../BrandLogo";
import { DisabledReason } from "../Explain";
import { OpenOption } from "./OptionsSettings";
import { ListSkeleton } from "./ui";
import { Select } from "../Select";

const FOLDERS = [
  "openclaw",
  "hermes",
  "claude_code",
  "nanobot",
  "zeroclaw",
  "nullclaw",
  "picoclaw",
  "path",
] as const;
type FolderChoice = (typeof FOLDERS)[number];

/** Codes of the `ssh` field the server answers with, each with its own explanation. */
const SSH_ERRORS = new Set([
  "not_allowed",
  "unreachable",
  "not_ssh",
  "host_key_changed",
  "key_refused",
  "remote_failed",
  "too_large",
  "timeout",
  "not_waiting",
]);

/** My Bragnan → Import → From a server (ADR-0057): this instance fetches the folder over SSH. */
export function SshImport({ onFetched }: { onFetched: (id: string) => void }) {
  const remotes = useAgentImportRemotes();
  if (remotes.isPending) return <ListSkeleton rows={2} />;
  const waiting = remotes.data?.[0];
  return waiting ? <Steps key={waiting.id} remote={waiting} onFetched={onFetched} /> : <NewRemoteForm />;
}

function useSshError() {
  const t = useTranslations("agentImports.ssh");
  const tc = useTranslations();
  return (e: unknown) => {
    const code = e instanceof ApiError ? e.fields.find((f) => f.field === "ssh")?.code : undefined;
    if (code && SSH_ERRORS.has(code)) return t(`errors.${code}`);
    const fields = fieldErrors(e, tc);
    return Object.values(fields)[0] ?? errorMessage(e, tc);
  };
}

function NewRemoteForm() {
  const t = useTranslations("agentImports.ssh");
  const tc = useTranslations();
  const create = useCreateAgentImportRemote();
  const [host, setHost] = useState("");
  const [port, setPort] = useState<number>(22);
  const [user, setUser] = useState("");
  const [folder, setFolder] = useState<FolderChoice>("openclaw");
  const [path, setPath] = useState("");
  const fields = create.error ? fieldErrors(create.error, tc) : {};

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const body: NewAgentImportRemote = {
      host: host.trim(),
      port,
      user: user.trim(),
      folder,
      path: folder === "path" ? path.trim() : null,
    };
    create.mutate(body);
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <p className="m-0 text-xs text-muted">{t("intro")}</p>
      <div className="grid gap-3 sm:grid-cols-[1fr_7rem]">
        <TextInput
          label={t("server")}
          placeholder="old-server.example.com"
          value={host}
          onChange={(e) => setHost(e.currentTarget.value)}
          error={fields.host}
          required
          autoComplete="off"
          spellCheck={false}
        />
        <NumberInput
          label={t("port")}
          value={port}
          min={1}
          max={65535}
          onChange={(v) => setPort(Number(v) || 22)}
          error={fields.port}
        />
      </div>
      <TextInput
        label={t("account")}
        description={t("accountHint")}
        value={user}
        onChange={(e) => setUser(e.currentTarget.value)}
        error={fields.user}
        required
        autoComplete="off"
        spellCheck={false}
      />
      <Select
        label={t("folder")}
        value={folder}
        onChange={(v) => setFolder((v as FolderChoice | null) ?? "openclaw")}
        data={FOLDERS.map((f) => ({
          value: f,
          label: t(`folders.${f}`),
          icon:
            f === "path" ? (
              <IconFolder size={18} stroke={1.6} aria-hidden="true" />
            ) : (
              <ServiceMark brand={assistantBrands[f]} name={t(`folders.${f}`)} />
            ),
        }))}
        allowDeselect={false}
      />
      {folder === "path" && (
        <TextInput
          label={t("path")}
          description={t("pathHint")}
          placeholder="~/agents/.openclaw"
          value={path}
          onChange={(e) => setPath(e.currentTarget.value)}
          error={fields.path}
          required
          spellCheck={false}
        />
      )}
      {create.error && Object.keys(fields).length === 0 && (
        <Alert color="red" icon={<IconAlertTriangle size={16} />}>
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <Button
        type="submit"
        className="self-start"
        leftSection={<IconKey size={16} />}
        loading={create.isPending}
      >
        {t("makeKey")}
      </Button>
      <small className="text-[11px] text-muted">{t("noPassword")}</small>
    </form>
  );
}

function Steps({ remote, onFetched }: { remote: AgentImportRemote; onFetched: (id: string) => void }) {
  const t = useTranslations("agentImports.ssh");
  const format = useFormatter();
  const sshError = useSshError();
  const hostKey = useAgentImportHostKey();
  const fetch = useFetchAgentImportRemote();
  const sure = useSure();
  const cancel = useCancelAgentImportRemote();
  const [key, setKey] = useState<AgentImportHostKey | null>(null);
  const [same, setSame] = useState(false);
  const [error, setError] = useState<string | null>(
    remote.error && SSH_ERRORS.has(remote.error) ? t(`errors.${remote.error}`) : null,
  );
  const where = `${remote.user}@${remote.host}${remote.port === 22 ? "" : `:${remote.port}`}`;

  const check = () => {
    setError(null);
    setSame(false);
    hostKey.mutate(remote.id, { onSuccess: setKey, onError: (e) => setError(sshError(e)) });
  };
  const go = () => {
    if (!key) return;
    setError(null);
    fetch.mutate(
      { id: remote.id, hostKey: key.fingerprint },
      { onSuccess: (i) => onFetched(i.id), onError: (e) => setError(sshError(e)) },
    );
  };

  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 flex items-center gap-2 text-[13px]">
        <IconServer size={16} aria-hidden />
        <span>{t("reading", { path: remote.path, where })}</span>
      </p>
      <Step n={1} title={t("allow.title")}>
        <p className="m-0 text-xs text-muted">{t("allow.intro", { user: remote.user })}</p>
        <code className="block break-all rounded-lg border border-line bg-surface px-3 py-2 text-[11px]">
          {remote.authorized_key}
        </code>
        <div className="flex flex-wrap items-center gap-2">
          <CopyButton value={remote.authorized_key}>
            {({ copied, copy }) => (
              <Button
                size="compact-xs"
                variant="default"
                leftSection={copied ? <IconCheck size={12} /> : <IconCopy size={12} />}
                onClick={copy}
              >
                {copied ? t("copied") : t("copy")}
              </Button>
            )}
          </CopyButton>
          <small className="text-[11px] text-muted">
            {t("allow.until", {
              time: format.dateTime(new Date(remote.expires_at), { dateStyle: "medium", timeStyle: "short" }),
            })}
          </small>
        </div>
        <p className="m-0 text-xs text-muted">{t("allow.restricted")}</p>
      </Step>
      <Step n={2} title={t("verify.title")}>
        <p className="m-0 text-xs text-muted">{t("verify.intro")}</p>
        <Button
          size="xs"
          variant="default"
          className="self-start"
          loading={hostKey.isPending}
          onClick={check}
        >
          {t("verify.check")}
        </Button>
        {key && (
          <>
            <div className="flex flex-col gap-1 rounded-lg border border-line bg-surface px-3 py-2">
              <small className="text-[11px] text-muted">{key.algorithm}</small>
              <code className="break-all text-[12px]">{key.fingerprint}</code>
            </div>
            <p className="m-0 text-xs text-muted">
              {t("verify.compare")}{" "}
              <code className="text-[11px]">ssh-keygen -lf /etc/ssh/{keyFile(key.algorithm)}</code>
            </p>
            <Checkbox
              checked={same}
              onChange={(e) => setSame(e.currentTarget.checked)}
              label={t("verify.same")}
            />
          </>
        )}
      </Step>
      <Step n={3} title={t("fetch.title")}>
        <p className="m-0 text-xs text-muted">{t("fetch.intro")}</p>
        <div className="flex flex-wrap gap-2">
          <DisabledReason reason={!key || !same ? t("fetch.needs") : null}>
            <Button disabled={!key || !same} loading={fetch.isPending} onClick={go}>
              {fetch.isPending ? t("fetch.running") : t("fetch.go")}
            </Button>
          </DisabledReason>
          <Button
            variant="subtle"
            color="gray"
            loading={cancel.isPending}
            onClick={() => void sure("importing", {}, () => cancel.mutate(remote.id))}
          >
            {t("cancel")}
          </Button>
        </div>
      </Step>
      {error && (
        <Alert color="red" icon={<IconAlertTriangle size={16} />}>
          {error}
        </Alert>
      )}
      {error === t("errors.not_allowed") && <OpenOption section="network" allow />}
    </div>
  );
}

/** The host key file an OpenSSH server keeps for this algorithm. */
function keyFile(algorithm: string) {
  if (algorithm.startsWith("ecdsa")) return "ssh_host_ecdsa_key.pub";
  if (algorithm.includes("rsa")) return "ssh_host_rsa_key.pub";
  return "ssh_host_ed25519_key.pub";
}

function Step({ n, title, children }: { n: number; title: string; children: React.ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h4 className="m-0 flex items-center gap-2 text-[13px] font-semibold">
        <Badge circle size="sm" variant="light" aria-hidden>
          {n}
        </Badge>
        {title}
      </h4>
      {children}
    </section>
  );
}
