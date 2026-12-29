"use client";

import {
  Button,
  CopyButton,
  Modal,
  PasswordInput,
  SegmentedControl,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconPlugConnected,
  IconPlus,
  IconRefresh,
  IconRobot,
  IconTerminal2,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { Unfold } from "@/components/Unfold";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  goToSignIn,
  useAcceptMcpTools,
  useCheckMcpServer,
  useCreateMcpServer,
  useDeleteMcpServer,
  useMcpServers,
  useMcpSignIn,
  useMcpSignInAgain,
  useUpdateMcpServer,
  type McpServer,
  type McpToolEntry,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { rich } from "@/lib/rich";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge, Explained } from "../Explain";
import { McpProposalCard, McpSignInOffer, useMcpFailure } from "./McpProposal";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Variable = { name: string; value: string };

/** An address, a program in the sandbox, or an agent outside. */
type Kind = "http" | "stdio" | "a2a";

/** The variables a program is started with, as the API takes them. */
function toEnv(vars: Variable[]): Record<string, string> {
  return Object.fromEntries(vars.filter((v) => v.name.trim()).map((v) => [v.name.trim(), v.value]));
}

/** Name and value pairs; values are typed, never shown back by the server. */
function Variables({ vars, onChange }: { vars: Variable[]; onChange: (v: Variable[]) => void }) {
  const t = useTranslations("mcp");
  const set = (i: number, v: Partial<Variable>) =>
    onChange(vars.map((x, j) => (j === i ? { ...x, ...v } : x)));
  return (
    <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
      <legend className="mb-1 p-0 text-sm font-medium">{t("env")}</legend>
      <p className="m-0 text-xs text-muted">{t("envHint")}</p>
      {vars.map((v, i) => (
        <div key={i} className="flex items-end gap-2">
          <TextInput
            className="flex-1"
            size="xs"
            label={t("envName")}
            autoComplete="off"
            spellCheck={false}
            value={v.name}
            onChange={(e) => set(i, { name: e.currentTarget.value.toUpperCase() })}
          />
          <PasswordInput
            className="flex-1"
            size="xs"
            label={t("envValue")}
            autoComplete="off"
            value={v.value}
            onChange={(e) => set(i, { value: e.currentTarget.value })}
          />
          <Tooltip label={t("envRemove", { name: v.name || String(i + 1) })}>
            <Button
              size="xs"
              variant="subtle"
              color="gray"
              aria-label={t("envRemove", { name: v.name || String(i + 1) })}
              onClick={() => onChange(vars.filter((_, j) => j !== i))}
            >
              <IconX size={14} aria-hidden="true" />
            </Button>
          </Tooltip>
        </div>
      ))}
      <div>
        <DisabledReason reason={vars.length >= 64 ? t("envMax") : null}>
          <Button
            size="compact-xs"
            variant="default"
            leftSection={<IconPlus size={12} aria-hidden="true" />}
            disabled={vars.length >= 64}
            onClick={() => onChange([...vars, { name: "", value: "" }])}
          >
            {t("envAdd")}
          </Button>
        </DisabledReason>
      </div>
    </fieldset>
  );
}

/** My Bragnan → Other apps (MCP) (C-003): servers the assistant uses, and Bragnan's own MCP endpoint. */
export function McpSettings() {
  const t = useTranslations("mcp");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useMcpServers();
  const [adding, setAdding] = useState(false);
  // One that a pack names: its form is open, filled in, and nothing is asked of it before the person says so.
  const draft = useUi((s) => s.serverDraft);
  const dropServer = useUi((s) => s.dropServer);
  const proposed = data?.servers.filter((s) => s.proposal) ?? [];
  const servers = data?.servers.filter((s) => !s.proposal) ?? [];
  return (
    <div className="flex flex-col gap-4">
      {proposed.length > 0 && (
        <Card id="mcp-proposed" title={t("proposed.title")} intro={t("proposed.intro")}>
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("proposed.title")}>
            {proposed.map((s) => (
              <McpProposalCard key={s.id} server={s} />
            ))}
          </ul>
        </Card>
      )}
      <Card
        id="mcp-servers"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button size="xs" leftSection={<IconPlugConnected size={14} />} onClick={() => setAdding(true)}>
            {t("add")}
          </Button>
        }
      >
        {isLoading ? (
          <ListSkeleton rows={2} />
        ) : error ? (
          <div className="flex items-center gap-3 text-sm">
            {errorMessage(error, tc)}
            <Button size="xs" variant="default" onClick={() => refetch()}>
              {tc("common.retry")}
            </Button>
          </div>
        ) : !servers.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
            {servers.map((s) => (
              <ServerRow key={s.id} server={s} />
            ))}
          </ul>
        )}
      </Card>
      {data && (
        <Card id="mcp-endpoint" title={t("endpoint.title")} intro={t("endpoint.intro")}>
          <div className="flex flex-wrap items-center gap-2">
            <code
              className="rounded-lg border border-line bg-surface px-2 py-1 text-xs"
              aria-label={t("endpoint.url")}
            >
              {data.endpoint}
            </code>
            <CopyButton value={data.endpoint}>
              {({ copied, copy }) => (
                <Button size="compact-xs" variant="default" onClick={copy}>
                  {copied ? t("copied") : t("copy")}
                </Button>
              )}
            </CopyButton>
          </div>
          <p className="m-0 text-xs text-muted">{t.rich("endpoint.rules", rich)}</p>
        </Card>
      )}
      <AddServer
        key={draft?.url ?? "own"}
        first={draft}
        opened={adding || draft !== null}
        programs={data?.programs ?? false}
        agents={data?.agents ?? false}
        onClose={() => {
          setAdding(false);
          dropServer();
        }}
      />
    </div>
  );
}

/** What a tool is called: those of an agent outside are Bragnan's own, so their names are translated. */
function useToolName() {
  const t = useTranslations("mcp");
  return (tool: McpToolEntry) =>
    tool.address && (tool.name === "ask" || tool.name === "follow")
      ? t(`agent.tools.${tool.name}`)
      : (tool.title ?? tool.name);
}

function ToolLine({ tool, children }: { tool: McpToolEntry; children?: React.ReactNode }) {
  const t = useTranslations("mcp");
  const nameOf = useToolName();
  const follows = Boolean(tool.address) && tool.name === "follow";
  return (
    <li className="flex items-start gap-3 py-2">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <b className="text-[13px] font-medium">{nameOf(tool)}</b>
          {tool.read_only ? (
            <InfoBadge info={t("readOnlyInfo")} size="xs" variant="dot" color="teal">
              {t("readOnly")}
            </InfoBadge>
          ) : tool.destructive ? (
            <InfoBadge info={t("destructiveInfo")} size="xs" variant="dot" color="red">
              {t("destructive")}
            </InfoBadge>
          ) : (
            <InfoBadge
              info={tool.address ? t("agent.sendsInfo") : t("changesInfo")}
              size="xs"
              variant="dot"
              color="yellow"
            >
              {tool.address ? t("agent.sends") : t("changes")}
            </InfoBadge>
          )}
          {tool.audience === "screens" ? (
            <InfoBadge info={t("screenOnlyInfo")} size="xs" variant="dot" color="gray">
              {t("screenOnly")}
            </InfoBadge>
          ) : (
            tool.has_screen && (
              <InfoBadge info={t("screenInfo")} size="xs" variant="dot" color="accent">
                {t("screen")}
              </InfoBadge>
            )
          )}
        </div>
        {tool.description && (
          <p className="m-0 mt-1 text-xs whitespace-pre-line text-muted">
            {follows ? t("agent.tools.followAbout") : tool.description}
          </p>
        )}
        {tool.address && !follows && (
          <small className="mt-1 block text-[11px] break-all text-muted">
            {t("agent.answersAt", { address: tool.address })}
          </small>
        )}
      </div>
      {children}
    </li>
  );
}

function ServerRow({ server: s }: { server: McpServer }) {
  const tips = useTranslations("tips");
  const t = useTranslations("mcp");
  const ago = useRelativeTime();
  const notify = useNotify();
  const failure = useMcpFailure();
  const nameOf = useToolName();
  const check = useCheckMcpServer();
  const accept = useAcceptMcpTools();
  const update = useUpdateMcpServer();
  const remove = useDeleteMcpServer();
  const signIn = useMcpSignInAgain();
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState(false);
  const program = s.transport === "stdio";
  const agent = s.transport === "a2a";
  const waiting = s.status === "sign_in";
  // Signed in through OAuth, or refused without a token: a sign-in is what it needs.
  const signedOut =
    !program && !agent && (waiting || (s.status === "unauthorized" && (s.oauth || !s.has_token)));
  const setTool = (name: string, on: boolean) => {
    const off = new Set(s.tools.filter((x) => !x.enabled).map((x) => x.name));
    if (on) off.delete(name);
    else off.add(name);
    update.mutate({ id: s.id, body: { disabled_tools: [...off] } }, { onError: notify.error });
  };
  const status =
    s.status === "ok" ? (
      <InfoBadge info={t("statusInfo.ok")} size="sm" variant="dot" color="teal">
        {t("status.ok")}
      </InfoBadge>
    ) : s.status === "review" ? (
      <InfoBadge info={t("statusInfo.review")} size="sm" variant="dot" color="yellow">
        {t("status.review")}
      </InfoBadge>
    ) : waiting ? (
      <InfoBadge info={t("statusInfo.signIn")} size="sm" variant="dot" color="yellow">
        {t("status.signIn")}
      </InfoBadge>
    ) : (
      <InfoBadge info={t("statusInfo.error")} size="sm" variant="dot" color="red">
        {t("status.error")}
      </InfoBadge>
    );
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        {program ? (
          <IconTerminal2 size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        ) : agent ? (
          <IconRobot size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        ) : (
          <IconPlugConnected size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        )}
        <div className="words">
          <div className="flex flex-wrap items-center gap-2">
            <b className="text-[13px] font-medium">{s.name}</b>
            {status}
            {program && (
              <InfoBadge info={t("programInfo")} size="xs" variant="light" color="gray">
                {t("program")}
              </InfoBadge>
            )}
            {agent && (
              <InfoBadge info={t("agent.info")} size="xs" variant="light" color="gray">
                {t("agent.kind")}
              </InfoBadge>
            )}
            {program && s.network && (
              <InfoBadge info={t("internetInfo")} size="xs" variant="light" color="blue">
                {t("internet")}
              </InfoBadge>
            )}
          </div>
          <small className="block truncate text-[11px] text-muted">
            {program ? <code>{s.command?.join(" ")}</code> : s.url}
            {s.checked_at && ` · ${t("checked", { date: ago(s.checked_at) })}`}
          </small>
          {program && s.env_names.length > 0 && (
            <small className="block truncate text-[11px] text-muted">
              {t("envNames", { names: s.env_names.join(", ") })}
            </small>
          )}
          {s.status !== "ok" && s.status !== "review" && (
            <Notice className="mt-1.5">
              {signedOut
                ? t("signIn.needed")
                : (failure(s.status, program ? "program" : agent ? "agent" : "server") ??
                  t("errors.refused"))}
            </Notice>
          )}
        </div>
        <Switch
          color="accent"
          label={t("enabled")}
          checked={s.enabled}
          disabled={update.isPending}
          onChange={(e) =>
            update.mutate({ id: s.id, body: { enabled: e.currentTarget.checked } }, { onError: notify.error })
          }
        />
        {signedOut && (
          <Button
            size="compact-sm"
            loading={signIn.isPending}
            onClick={() =>
              signIn.mutate(s.id, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error })
            }
          >
            {t("signIn.again")}
          </Button>
        )}
        {program && (
          <Explained info={tips("server.variables")}>
            <Button size="compact-sm" variant="default" onClick={() => setEditing(true)}>
              {t("variables")}
            </Button>
          </Explained>
        )}
        <Explained info={tips("server.check")}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconRefresh size={14} aria-hidden="true" />}
            loading={check.isPending}
            onClick={() => check.mutate(s.id, { onError: notify.error })}
          >
            {t("check")}
          </Button>
        </Explained>
        <Tooltip label={t("remove", { name: s.name })}>
          <Button
            size="compact-sm"
            variant="subtle"
            color="red"
            aria-label={t("remove", { name: s.name })}
            loading={remove.isPending}
            onClick={async () => {
              const asked = {
                message: t("removeConfirm", { name: s.name }),
                confirmLabel: t("remove", { name: s.name }),
              };
              if (!(await confirmAction(asked))) return;
              remove.mutate(s.id, { onError: notify.error });
            }}
          >
            <IconTrash size={14} aria-hidden="true" />
          </Button>
        </Tooltip>
      </div>

      {s.sign_in_offered && <McpSignInOffer server={s} />}

      {s.pending_tools && (
        <div
          className="flex flex-col gap-2 rounded-lg border border-yellow-500/50 p-3"
          role="region"
          aria-label={t("review.title")}
        >
          <b className="text-[13px]">{t("review.title")}</b>
          <p className="m-0 text-xs text-muted">{t("review.intro")}</p>
          <ul className="m-0 list-none divide-y divide-line p-0">
            {s.pending_tools.map((tool) => (
              <ToolLine key={tool.name} tool={tool} />
            ))}
          </ul>
          <div>
            <Button
              size="compact-sm"
              loading={accept.isPending}
              onClick={() =>
                accept.mutate(s.id, {
                  onSuccess: () => notify.saved(t("review.accepted")),
                  onError: notify.error,
                })
              }
            >
              {t("review.accept")}
            </Button>
          </div>
        </div>
      )}

      <div>
        <Unfold open={open} onToggle={() => setOpen((o) => !o)}>
          {t("tools", { count: s.tools.length })}
        </Unfold>
        {open && (
          <ul className="m-0 list-none divide-y divide-line p-0" aria-label={t("toolsOf", { name: s.name })}>
            {s.tools.map((tool) => (
              <ToolLine key={tool.name} tool={tool}>
                <Switch
                  size="xs"
                  color="accent"
                  aria-label={t("useTool", { name: nameOf(tool) })}
                  checked={tool.enabled}
                  disabled={update.isPending}
                  onChange={(e) => setTool(tool.name, e.currentTarget.checked)}
                />
              </ToolLine>
            ))}
          </ul>
        )}
      </div>
      {program && <EditProgram server={s} opened={editing} onClose={() => setEditing(false)} />}
    </li>
  );
}

/** Replaces a program's variables (values are typed again) and its network access. */
function EditProgram({
  server: s,
  opened,
  onClose,
}: {
  server: McpServer;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("mcp");
  const tc = useTranslations();
  const notify = useNotify();
  const failure = useMcpFailure();
  const update = useUpdateMcpServer();
  // Network can be turned off at any time, and on only when the sandbox has internet access.
  const online = useMcpServers().data?.programs_online ?? false;
  const fresh = () => s.env_names.map((name) => ({ name, value: "" }));
  const [vars, setVars] = useState<Variable[]>(fresh);
  const [network, setNetwork] = useState(s.network);
  const errs = fieldErrors(update.error, tc);
  if (update.error instanceof ApiError) {
    for (const f of update.error.fields) {
      if (f.field === "env")
        errs.env =
          f.code === "invalid" ? t("programErrors.env") : (failure(f.code, "program") ?? t("errors.refused"));
    }
  }
  const close = () => {
    setVars(fresh());
    setNetwork(s.network);
    update.reset();
    onClose();
  };
  return (
    <Modal
      opened={opened}
      onClose={close}
      title={t("variablesOf", { name: s.name })}
      centered
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          update.mutate(
            { id: s.id, body: { env: toEnv(vars), network } },
            {
              onSuccess: () => {
                notify.saved(tc("common.saved"));
                close();
              },
              onError: (err) => {
                if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
              },
            },
          );
        }}
      >
        <p className="m-0 text-xs text-muted">{t("variablesHint")}</p>
        <Variables vars={vars} onChange={setVars} />
        {errs.env && <Notice role="alert">{errs.env}</Notice>}
        {(online || s.network) && (
          <DisabledReason reason={!online && !network ? t("networkOff") : null}>
            <Switch
              color="accent"
              label={t("network")}
              description={t("networkHint")}
              checked={network}
              error={errs.network}
              disabled={!online && !network}
              onChange={(e) => setNetwork(e.currentTarget.checked)}
            />
          </DisabledReason>
        )}
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={close}>
            {tc("common.cancel")}
          </Button>
          <Button type="submit" loading={update.isPending}>
            {t("checkAndSave")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

function AddServer({
  first,
  opened,
  programs,
  agents,
  onClose,
}: {
  /** What the form begins with. */
  first?: { name: string; url: string } | null;
  opened: boolean;
  programs: boolean;
  agents: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("mcp");
  const tc = useTranslations();
  const create = useCreateMcpServer();
  const signIn = useMcpSignIn();
  const online = useMcpServers().data?.programs_online ?? false;
  const notify = useNotify();
  const failure = useMcpFailure();
  const [name, setName] = useState(first?.name ?? "");
  const [url, setUrl] = useState(first?.url ?? "");
  const [token, setToken] = useState("");
  const [kind, setKind] = useState<Kind>("http");
  const [command, setCommand] = useState("");
  const [vars, setVars] = useState<Variable[]>([]);
  const [network, setNetwork] = useState(false);
  // Added, and it offers a sign-in too: proposed here before the window closes.
  const [offers, setOffers] = useState<McpServer | null>(null);
  const program = programs && kind === "stdio";
  const agent = agents && kind === "a2a";
  const err = signIn.error ?? create.error;
  const errs = fieldErrors(err, tc);
  let wantsSignIn = false;
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      if (f.field === "url" && f.code === "sign_in_required") {
        wantsSignIn = true;
        delete errs.url;
        continue;
      }
      const own =
        f.field === "command"
          ? failure(f.code, "program")
          : f.field === "env"
            ? t("programErrors.env")
            : f.field === "url" || (f.field === "token" && f.code !== "invalid")
              ? failure(f.code, agent ? "agent" : "server")
              : null;
      if (own) errs[f.field] = own;
    }
  }
  const close = () => {
    setName("");
    setUrl("");
    setToken("");
    setKind("http");
    setCommand("");
    setVars([]);
    setNetwork(false);
    setOffers(null);
    create.reset();
    signIn.reset();
    onClose();
  };
  if (offers)
    return (
      <Modal
        opened={opened}
        onClose={close}
        title={t("proposed.connected", { name: offers.name })}
        centered
        closeButtonProps={{ "aria-label": tc("common.close") }}
      >
        <div className="flex flex-col gap-3">
          <McpSignInOffer server={offers} />
          <div className="flex justify-end">
            <Button variant="default" onClick={close}>
              {t("signIn.later")}
            </Button>
          </div>
        </div>
      </Modal>
    );
  return (
    <Modal
      opened={opened}
      onClose={close}
      title={t("add")}
      centered
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          const body = program
            ? {
                name,
                command: command
                  .split("\n")
                  .map((a) => a.trim())
                  .filter(Boolean),
                env: toEnv(vars),
                network,
              }
            : { name, url, token: token.trim() || null, agent };
          create.mutate(body, {
            onSuccess: (server) => {
              notify.saved(t("added"));
              if (server.sign_in_offered) setOffers(server);
              else close();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          });
        }}
      >
        <TextInput
          label={t("name")}
          required
          value={name}
          error={errs.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        {(programs || agents) && (
          <SegmentedControl
            aria-label={t("kind")}
            value={kind}
            onChange={(v) => {
              setKind(v as Kind);
              create.reset();
            }}
            data={[
              { value: "http", label: t("kindHttp") },
              ...(programs ? [{ value: "stdio", label: t("kindProgram") }] : []),
              ...(agents ? [{ value: "a2a", label: t("agent.kind") }] : []),
            ]}
          />
        )}
        {program ? (
          <>
            <Textarea
              label={t("command")}
              description={t("commandHint")}
              required
              autosize
              minRows={2}
              maxRows={8}
              spellCheck={false}
              classNames={{ input: "font-mono" }}
              value={command}
              error={errs.command}
              onChange={(e) => setCommand(e.currentTarget.value)}
            />
            <Variables vars={vars} onChange={setVars} />
            {errs.env && <Notice role="alert">{errs.env}</Notice>}
            {online && (
              <Switch
                color="accent"
                label={t("network")}
                description={t("networkHint")}
                checked={network}
                error={errs.network}
                onChange={(e) => setNetwork(e.currentTarget.checked)}
              />
            )}
          </>
        ) : (
          <>
            <TextInput
              label={agent ? t("agent.url") : t("url")}
              description={agent ? t("agent.urlHint") : t("urlHint")}
              required
              type="url"
              placeholder="https://"
              value={url}
              error={errs.url}
              onChange={(e) => setUrl(e.currentTarget.value)}
            />
            <PasswordInput
              label={t("token")}
              description={agent ? t("agent.tokenHint") : t("tokenHint")}
              autoComplete="off"
              value={token}
              error={errs.token}
              onChange={(e) => setToken(e.currentTarget.value)}
            />
          </>
        )}
        {!program && wantsSignIn && (
          <div
            className="flex flex-col gap-2 rounded-lg border border-line p-3"
            role="region"
            aria-label={t("signIn.title")}
          >
            <p className="m-0 text-xs">{t("signIn.required")}</p>
            <div>
              <Button
                size="compact-sm"
                loading={signIn.isPending}
                onClick={() =>
                  signIn.mutate(
                    { name, url },
                    {
                      onSuccess: (r) => goToSignIn(r.url),
                      onError: (e) => {
                        if (!(e instanceof ApiError) || !e.fields.length) notify.error(e);
                      },
                    },
                  )
                }
              >
                {t("signIn.button")}
              </Button>
            </div>
          </div>
        )}
        <p className="m-0 text-xs text-muted">{agent ? t("agent.risks") : t("risks")}</p>
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={close}>
            {tc("common.cancel")}
          </Button>
          <Button type="submit" loading={create.isPending}>
            {t("checkAndAdd")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
