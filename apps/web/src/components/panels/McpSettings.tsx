"use client";

import { Badge, Button, CopyButton, Modal, PasswordInput, Switch, TextInput } from "@mantine/core";
import { IconPlugConnected, IconRefresh, IconTrash } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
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
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

/** Failures a server check can report (field `url` or `token`). */
const FAILURES = new Set([
  "invalid",
  "not_allowed",
  "unreachable",
  "unauthorized",
  "not_mcp",
  "unsupported_version",
  "too_large",
  "timeout",
  "refused",
  "not_oauth",
  "no_pkce",
  "no_registration",
  "invalid_response",
]);

function useFailure() {
  const t = useTranslations("mcp");
  return (code: string) => (FAILURES.has(code) ? t(`errors.${code}`) : null);
}

/** Settings → MCP (C-003): servers the assistant uses, and Bragnan's own MCP endpoint. */
export function McpSettings() {
  const t = useTranslations("mcp");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useMcpServers();
  const [adding, setAdding] = useState(false);
  return (
    <div className="flex flex-col gap-4">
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
        ) : !data?.servers.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
            {data.servers.map((s) => (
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
          <p className="m-0 text-xs text-muted">{t("endpoint.rules")}</p>
        </Card>
      )}
      <AddServer opened={adding} onClose={() => setAdding(false)} />
    </div>
  );
}

function ToolLine({ tool, children }: { tool: McpToolEntry; children?: React.ReactNode }) {
  const t = useTranslations("mcp");
  return (
    <li className="flex items-start gap-3 py-2">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <b className="text-[13px] font-medium">{tool.title ?? tool.name}</b>
          {tool.read_only ? (
            <Badge size="xs" variant="dot" color="teal">
              {t("readOnly")}
            </Badge>
          ) : tool.destructive ? (
            <Badge size="xs" variant="dot" color="red">
              {t("destructive")}
            </Badge>
          ) : (
            <Badge size="xs" variant="dot" color="yellow">
              {t("changes")}
            </Badge>
          )}
        </div>
        {tool.description && <p className="m-0 mt-1 text-xs text-muted">{tool.description}</p>}
      </div>
      {children}
    </li>
  );
}

function ServerRow({ server: s }: { server: McpServer }) {
  const t = useTranslations("mcp");
  const format = useFormatter();
  const notify = useNotify();
  const failure = useFailure();
  const check = useCheckMcpServer();
  const accept = useAcceptMcpTools();
  const update = useUpdateMcpServer();
  const remove = useDeleteMcpServer();
  const signIn = useMcpSignInAgain();
  const [open, setOpen] = useState(false);
  const waiting = s.status === "sign_in";
  // Signed in through OAuth, or refused without a token: a sign-in is what it needs.
  const signedOut = waiting || (s.status === "unauthorized" && (s.oauth || !s.has_token));
  const setTool = (name: string, on: boolean) => {
    const off = new Set(s.tools.filter((x) => !x.enabled).map((x) => x.name));
    if (on) off.delete(name);
    else off.add(name);
    update.mutate({ id: s.id, body: { disabled_tools: [...off] } }, { onError: notify.error });
  };
  const status =
    s.status === "ok" ? (
      <Badge size="sm" variant="dot" color="teal">
        {t("status.ok")}
      </Badge>
    ) : s.status === "review" ? (
      <Badge size="sm" variant="dot" color="yellow">
        {t("status.review")}
      </Badge>
    ) : waiting ? (
      <Badge size="sm" variant="dot" color="yellow">
        {t("status.signIn")}
      </Badge>
    ) : (
      <Badge size="sm" variant="dot" color="red">
        {t("status.error")}
      </Badge>
    );
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <IconPlugConnected size={20} className="text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <b className="text-[13px] font-medium">{s.name}</b>
            {status}
          </div>
          <small className="block truncate text-[11px] text-muted">
            {s.url}
            {s.checked_at && ` · ${t("checked", { date: format.relativeTime(new Date(s.checked_at)) })}`}
          </small>
          {s.status !== "ok" && s.status !== "review" && (
            <small className="block text-[11px] text-red-600">
              {signedOut ? t("signIn.needed") : (failure(s.status) ?? t("errors.refused"))}
            </small>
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
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconRefresh size={14} aria-hidden="true" />}
          loading={check.isPending}
          onClick={() => check.mutate(s.id, { onError: notify.error })}
        >
          {t("check")}
        </Button>
        <Button
          size="compact-sm"
          variant="subtle"
          color="red"
          aria-label={t("remove", { name: s.name })}
          loading={remove.isPending}
          onClick={() => {
            if (!window.confirm(t("removeConfirm", { name: s.name }))) return;
            remove.mutate(s.id, { onError: notify.error });
          }}
        >
          <IconTrash size={14} aria-hidden="true" />
        </Button>
      </div>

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
        <Button size="compact-xs" variant="subtle" onClick={() => setOpen((o) => !o)} aria-expanded={open}>
          {t("tools", { count: s.tools.length })}
        </Button>
        {open && (
          <ul className="m-0 list-none divide-y divide-line p-0" aria-label={t("toolsOf", { name: s.name })}>
            {s.tools.map((tool) => (
              <ToolLine key={tool.name} tool={tool}>
                <Switch
                  size="xs"
                  color="accent"
                  aria-label={t("useTool", { name: tool.title ?? tool.name })}
                  checked={tool.enabled}
                  disabled={update.isPending}
                  onChange={(e) => setTool(tool.name, e.currentTarget.checked)}
                />
              </ToolLine>
            ))}
          </ul>
        )}
      </div>
    </li>
  );
}

function AddServer({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("mcp");
  const tc = useTranslations();
  const create = useCreateMcpServer();
  const signIn = useMcpSignIn();
  const notify = useNotify();
  const failure = useFailure();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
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
      const own = f.field === "url" || (f.field === "token" && f.code !== "invalid") ? failure(f.code) : null;
      if (own) errs[f.field] = own;
    }
  }
  const close = () => {
    setName("");
    setUrl("");
    setToken("");
    create.reset();
    signIn.reset();
    onClose();
  };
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
          create.mutate(
            { name, url, token: token.trim() || null },
            {
              onSuccess: () => {
                notify.saved(t("added"));
                close();
              },
              onError: (err) => {
                if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
              },
            },
          );
        }}
      >
        <TextInput
          label={t("name")}
          required
          value={name}
          error={errs.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <TextInput
          label={t("url")}
          description={t("urlHint")}
          required
          type="url"
          placeholder="https://"
          value={url}
          error={errs.url}
          onChange={(e) => setUrl(e.currentTarget.value)}
        />
        <PasswordInput
          label={t("token")}
          description={t("tokenHint")}
          autoComplete="off"
          value={token}
          error={errs.token}
          onChange={(e) => setToken(e.currentTarget.value)}
        />
        {wantsSignIn && (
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
        <p className="m-0 text-xs text-muted">{t("risks")}</p>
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
