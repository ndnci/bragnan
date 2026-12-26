"use client";

import { Alert, Badge, Button, Checkbox, CopyButton, NumberInput, Radio, TextInput } from "@mantine/core";
import {
  IconAlertTriangle,
  IconCheck,
  IconCopy,
  IconFolder,
  IconKey,
  IconMessage,
  IconPlayerPlay,
  IconSearch,
  IconServer,
  IconSparkles,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { assistantBrands } from "@/lib/brands";
import {
  useAgentImportHostKey,
  useAgentImportRemotes,
  useCancelAgentImportRemote,
  useCreateAgentImportRemote,
  useFetchAgentImportRemote,
  useStartAgentImportRemote,
  type AgentImportHostKey,
  type AgentImportRemote,
  type NewAgentImportRemote,
} from "@/lib/api";
import { ApiError } from "@bragnan/sdk";
import { useOffered } from "@/lib/access";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { useUi } from "@/lib/store";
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
type FolderChoice = (typeof FOLDERS)[number] | "unknown";
type Way = NonNullable<NewAgentImportRemote["mode"]>;
type Freedom = NonNullable<NewAgentImportRemote["freedom"]>;

/** What was written for a server, to try the other way without writing it again. */
type Draft = Pick<AgentImportRemote, "host" | "port" | "user" | "folder" | "path">;

/** The switch of the instance (contracts/features.json). */
const ASSISTANT = "import_assistant";

/** Failures the assistant can sort out by looking at the server. */
const IT_CAN_HELP = new Set(["remote_failed", "not_from_an_agent"]);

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
  "one_at_a_time",
]);

/**
 * My Bragnan → Import → From a server (ADR-0057): this instance fetches the folder over SSH, or the assistant takes
 * care of the server (ADR-0181).
 */
export function SshImport({ onFetched }: { onFetched: (id: string) => void }) {
  const remotes = useAgentImportRemotes();
  const [again, setAgain] = useState<Draft | null>(null);
  if (remotes.isPending) return <ListSkeleton rows={2} />;
  const working = remotes.data?.find((r) => r.status === "working");
  const waiting = remotes.data?.find((r) => r.status === "waiting");
  return (
    <div className="flex flex-col gap-4">
      {working && <Working remote={working} />}
      {waiting ? (
        <Steps key={waiting.id} remote={waiting} onFetched={onFetched} onAsk={() => setAgain(waiting)} />
      ) : (
        <NewRemoteForm key={again ? "again" : "new"} again={again} busy={Boolean(working)} />
      )}
    </div>
  );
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

function NewRemoteForm({ again, busy }: { again: Draft | null; busy: boolean }) {
  const t = useTranslations("agentImports.ssh");
  const tc = useTranslations();
  const create = useCreateAgentImportRemote();
  const offered = useOffered(ASSISTANT);
  const [way, setWay] = useState<Way>(again ? "assistant" : "simple");
  const [freedom, setFreedom] = useState<Freedom>("ask");
  const [host, setHost] = useState(again?.host ?? "");
  const [port, setPort] = useState<number>(again?.port ?? 22);
  const [user, setUser] = useState(again?.user ?? "");
  const [folder, setFolder] = useState<FolderChoice>(again?.folder ?? "openclaw");
  const [path, setPath] = useState(again?.folder === "path" ? again.path : "");
  const asked = offered && way === "assistant";
  const folders: FolderChoice[] = asked ? ["unknown", ...FOLDERS] : [...FOLDERS];
  const choose = (to: Way) => {
    setWay(to);
    // The assistant finds it; the simple way has to be told.
    if (to === "assistant" && !path) setFolder("unknown");
    if (to === "simple" && folder === "unknown") setFolder("openclaw");
  };
  const sshError = useSshError();
  const fields = create.error ? fieldErrors(create.error, tc) : {};

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const body: NewAgentImportRemote = {
      host: host.trim(),
      port,
      user: user.trim(),
      folder,
      path: folder === "path" ? path.trim() : null,
      mode: asked ? "assistant" : "simple",
      freedom,
    };
    create.mutate(body);
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <p className="m-0 text-xs text-muted">{t("intro")}</p>
      {offered && (
        <Radio.Group value={way} onChange={(v) => choose(v as Way)} label={t("way.title")}>
          <div className="mt-2 grid gap-2 sm:grid-cols-2">
            {(["simple", "assistant"] as const).map((w) => (
              <div key={w} className="rounded-xl border border-line px-3 py-2 has-[:checked]:border-accent">
                <Radio value={w} label={t(`way.${w}.name`)} description={t(`way.${w}.about`)} />
              </div>
            ))}
          </div>
        </Radio.Group>
      )}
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
        data={folders.map((f) => ({
          value: f,
          label: t(`folders.${f}`),
          icon:
            f === "unknown" ? (
              <IconSearch size={18} stroke={1.6} aria-hidden="true" />
            ) : f === "path" ? (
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
      {asked && (
        <>
          <Radio.Group value={freedom} onChange={(v) => setFreedom(v as Freedom)} label={t("freedom.title")}>
            <div className="mt-2 flex flex-col gap-2">
              {(["ask", "alone"] as const).map((f) => (
                <Radio
                  key={f}
                  value={f}
                  label={t(`freedom.${f}.name`)}
                  description={t(`freedom.${f}.about`)}
                />
              ))}
            </div>
          </Radio.Group>
          <Alert color="yellow" icon={<IconAlertTriangle size={16} />}>
            {t(freedom === "alone" ? "freedom.alone.care" : "freedom.ask.care")}
          </Alert>
        </>
      )}
      {create.error && Object.keys(fields).every((f) => f === "ssh") && (
        <Alert color="red" icon={<IconAlertTriangle size={16} />}>
          {sshError(create.error)}
        </Alert>
      )}
      <DisabledReason reason={asked && busy ? t("errors.one_at_a_time") : null}>
        <Button
          type="submit"
          className="self-start"
          leftSection={<IconKey size={16} />}
          disabled={asked && busy}
          loading={create.isPending}
        >
          {t("makeKey")}
        </Button>
      </DisabledReason>
      <small className="text-[11px] text-muted">{t(asked ? "noPasswordAssistant" : "noPassword")}</small>
    </form>
  );
}

const whereOf = (remote: AgentImportRemote) =>
  `${remote.user}@${remote.host}${remote.port === 22 ? "" : `:${remote.port}`}`;

/** The server the assistant is taking care of: its conversation, and the way to stop it. */
function Working({ remote }: { remote: AgentImportRemote }) {
  const t = useTranslations("agentImports.ssh.working");
  const go = useUi((s) => s.go);
  const cancel = useCancelAgentImportRemote();
  const last = remote.run_id;
  return (
    <Alert color="blue" icon={<IconSparkles size={16} />} title={t("title", { where: whereOf(remote) })}>
      <div className="flex flex-col gap-3">
        <span>{t("about")}</span>
        <div className="flex flex-wrap gap-2">
          {last && (
            <Button
              size="xs"
              leftSection={<IconMessage size={14} />}
              onClick={() => go({ panel: null, request: last })}
            >
              {t("open")}
            </Button>
          )}
          <Button
            size="xs"
            variant="default"
            leftSection={<IconTrash size={14} />}
            loading={cancel.isPending}
            onClick={async () => {
              if (await confirmAction({ message: t("stopConfirm"), confirmLabel: t("stop") }))
                cancel.mutate(remote.id);
            }}
          >
            {t("stop")}
          </Button>
        </div>
      </div>
    </Alert>
  );
}

function Steps({
  remote,
  onFetched,
  onAsk,
}: {
  remote: AgentImportRemote;
  onFetched: (id: string) => void;
  onAsk: () => void;
}) {
  const t = useTranslations("agentImports.ssh");
  const offered = useOffered(ASSISTANT);
  const openRequest = useUi((s) => s.openRequest);
  const start = useStartAgentImportRemote();
  const assistant = remote.mode === "assistant";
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
  const [failed, setFailed] = useState(remote.error ?? "");
  const where = whereOf(remote);

  const check = () => {
    setError(null);
    setSame(false);
    hostKey.mutate(remote.id, { onSuccess: setKey, onError: (e) => setError(sshError(e)) });
  };
  const go = () => {
    if (!key) return;
    setError(null);
    setFailed("");
    const onError = (e: unknown) => {
      setError(sshError(e));
      setFailed((e instanceof ApiError && e.fields[0]?.code) || "");
    };
    if (assistant) {
      const text = t(remote.folder === "unknown" ? "start.askUnknown" : "start.ask", {
        host: remote.host,
        path: remote.path,
      });
      start.mutate(
        { id: remote.id, hostKey: key.fingerprint, text },
        {
          onSuccess: ({ run }) =>
            openRequest({ id: run.id, question: text, conversationId: run.conversation_id }),
          onError,
        },
      );
      return;
    }
    fetch.mutate({ id: remote.id, hostKey: key.fingerprint }, { onSuccess: (i) => onFetched(i.id), onError });
  };
  /** The same server, by the other way: this key can only archive a folder, another one is made. */
  const ask = () => {
    onAsk();
    cancel.mutate(remote.id);
  };

  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 flex items-center gap-2 text-[13px]">
        <IconServer size={16} aria-hidden />
        <span>{assistant ? t("start.reading", { where }) : t("reading", { path: remote.path, where })}</span>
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
        {assistant ? (
          <Alert color="yellow" icon={<IconAlertTriangle size={16} />}>
            {t("allow.open", { user: remote.user })}
          </Alert>
        ) : (
          <p className="m-0 text-xs text-muted">{t("allow.restricted")}</p>
        )}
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
      <Step n={3} title={t(assistant ? "start.title" : "fetch.title")}>
        <p className="m-0 text-xs text-muted">
          {assistant ? t(`start.intro.${remote.freedom}`) : t("fetch.intro")}
        </p>
        <div className="flex flex-wrap gap-2">
          <DisabledReason reason={!key || !same ? t("fetch.needs") : null}>
            <Button
              disabled={!key || !same}
              loading={fetch.isPending || start.isPending}
              leftSection={assistant && <IconPlayerPlay size={16} />}
              onClick={go}
            >
              {assistant ? t("start.go") : fetch.isPending ? t("fetch.running") : t("fetch.go")}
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
          {offered && !assistant && IT_CAN_HELP.has(failed) && (
            <Button
              size="xs"
              variant="light"
              className="mt-2 flex"
              leftSection={<IconSparkles size={14} />}
              loading={cancel.isPending}
              onClick={ask}
            >
              {t("start.offer")}
            </Button>
          )}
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
