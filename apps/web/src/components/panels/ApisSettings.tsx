"use client";

import {
  Anchor,
  Button,
  Loader,
  Modal,
  PasswordInput,
  SegmentedControl,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconApi,
  IconExternalLink,
  IconKey,
  IconLogin2,
  IconPencil,
  IconPlus,
  IconRefresh,
  IconTrash,
  IconUserKey,
} from "@tabler/icons-react";
import type en from "@bragnan/i18n/messages/en.json";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { ServiceMark } from "@/components/BrandLogo";
import { confirmAction } from "@/components/Confirm";
import { CopyLine } from "@/components/CopyLine";
import { Notice } from "@/components/Notice";
import { Select } from "@/components/Select";
import { Unfold } from "@/components/Unfold";
import {
  useApiConnections,
  useApiOperations,
  useApiServices,
  goToSignIn,
  useApproveApiConnection,
  useCheckApiConnection,
  useCreateApiConnection,
  useDeclineApiConnection,
  useDeleteApiConnection,
  useOAuthProviders,
  useSignInApiConnection,
  useUpdateApiConnection,
  useVaultItems,
  type ApiAuth,
  type ApiConnection,
  type ApiKeyInput,
  type ApiOperation,
  type ApiService,
  type ApiSetup,
  type ApiSetupInput,
} from "@/lib/api";
import { brandLogos, type Brand } from "@/lib/brandLogos";
import { fieldOf, headerRows, headersToSend, type HeaderRow } from "@/lib/apiHeaders";
import { ApiError } from "@bragnan/sdk";
import { errorMessage, fieldErrors } from "@/lib/errors";
import type { Option, OptionGroup } from "@/lib/options";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge, Explained } from "../Explain";
import { HeaderRows } from "./apis/HeaderRows";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Texts = (typeof en)["apis"];

/** The mark of a ready-made service. */
export const brandOf = (service: string | null | undefined): Brand | null =>
  service && service in brandLogos ? (service as Brand) : null;

/** The failures this screen explains itself; the others are said as everywhere else. */
const ERRORS = [
  "unauthorized",
  "login_needed",
  "empty_key",
  "not_a_header",
  "no_key",
  "not_allowed",
  "unreachable",
  "timeout",
  "rate_limited",
  "not_found",
  "refused",
  "https_required",
  "not_graphql",
  "way_out",
  "address_refused",
  "not_openapi",
  "no_operations",
  "no_schema",
  "too_large",
  "cut",
  "contains_secret",
  "expired",
  "token_url",
  "authorize_url",
] as const satisfies readonly (keyof Texts["errors"])[];

/** `byHand`: for an API described by hand, whose key may be right and sent the wrong way. */
function useFailure(byHand = false) {
  const t = useTranslations("apis.errors");
  const ta = useTranslations("apis");
  return (code: string | null | undefined) => {
    if (byHand && code === "unauthorized") return t("refusedAsSent", { label: ta("auth") });
    const known = ERRORS.find((e) => e === code);
    return known ? t(known) : null;
  };
}

/** What is wrong, by field, in this screen's words when it has some. */
function useFieldErrors(err: unknown, byHand = false): Record<string, string> {
  const tc = useTranslations();
  const failure = useFailure(byHand);
  const errs = fieldErrors(err, tc);
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      const own = failure(f.code);
      if (own) errs[f.field] = own;
    }
  }
  return errs;
}

/** My Bragnan → APIs (ADR-0089): the services the assistant calls directly. */
export function ApisSettings() {
  const t = useTranslations("apis");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useApiConnections();
  const [adding, setAdding] = useState(false);
  const proposed = data?.filter((c) => c.proposal) ?? [];
  const connected = data?.filter((c) => c.setup) ?? [];
  return (
    <div className="flex flex-col gap-4">
      {proposed.length > 0 && (
        <Card id="apis-proposed" title={t("proposed.title")} intro={t("proposed.intro")}>
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("proposed.title")}>
            {proposed.map((c) => (
              <ProposalRow key={c.id} connection={c} />
            ))}
          </ul>
        </Card>
      )}
      <Card
        id="apis-connected"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button size="xs" leftSection={<IconPlus size={14} />} onClick={() => setAdding(true)}>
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
        ) : !connected.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
            {connected.map((c) => (
              <ConnectionRow key={c.id} connection={c} />
            ))}
          </ul>
        )}
      </Card>
      <AddApi opened={adding} onClose={() => setAdding(false)} />
    </div>
  );
}

/** Whether the person still has to sign in on the service's page: never done, or no longer accepted there. */
const waitsForSignIn = (c: ApiConnection) =>
  c.status === "sign_in" || (c.setup?.auth.as === "account" && c.status === "unauthorized");

/** After a connection is saved: its service's own page, when that is where it goes on. */
function useSignInThere() {
  const signIn = useSignInApiConnection();
  const notify = useNotify();
  return {
    pending: signIn.isPending,
    /** `left`: whatever comes of it, the connection is saved and its card has the button. */
    go: (id: string, left?: () => void) =>
      signIn.mutate(id, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error, onSettled: left }),
  };
}

function Mark({ setup, name }: { setup: ApiSetup; name: string }) {
  return setup.service ? (
    <ServiceMark brand={brandOf(setup.service)} name={name} size={22} />
  ) : (
    <IconApi size={22} className="shrink-0 text-accent" aria-hidden="true" />
  );
}

function ConnectionRow({ connection: c }: { connection: ApiConnection }) {
  const tips = useTranslations("tips");
  const t = useTranslations("apis");
  const ago = useRelativeTime();
  const notify = useNotify();
  const failure = useFailure(!c.setup?.service);
  const check = useCheckApiConnection();
  const update = useUpdateApiConnection();
  const remove = useDeleteApiConnection();
  const signIn = useSignInThere();
  const go = useUi((s) => s.go);
  const openItem = (item: string) => go({ panel: "vault", item });
  const [editing, setEditing] = useState(false);
  const [open, setOpen] = useState(false);
  const setup = c.setup;
  if (!setup) return null;
  const state = c.key_missing
    ? "noKey"
    : waitsForSignIn(c)
      ? "signIn"
      : c.status === "ok" || c.status === "answers" || c.status === "unchecked"
        ? c.status
        : "error";
  const color = {
    ok: "teal",
    answers: "blue",
    unchecked: "gray",
    noKey: "red",
    signIn: "yellow",
    error: "red",
  }[state];
  const verify = () =>
    check.mutate(c.id, {
      onSuccess: (now) => {
        const sentOtherwise = JSON.stringify(now.setup?.auth) !== JSON.stringify(setup.auth);
        if (now.status === "ok")
          notify.saved(t(sentOtherwise ? "checked.corrected" : "checked.ok", { name: now.name }));
        else if (now.status === "answers") notify.saved(t("checked.answers", { name: now.name }));
        else
          notify.warn(
            t("checked.failed", {
              name: now.name,
              reason: failure(now.status) ?? t("errors.refused"),
            }),
          );
      },
      onError: notify.error,
    });
  const change = (body: { enabled?: boolean; allow_changes?: boolean }) =>
    update.mutate({ id: c.id, body }, { onError: notify.error });
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <Mark setup={setup} name={c.name} />
        <div className="min-w-0 flex-1 basis-[200px]">
          <div className="flex flex-wrap items-center gap-2">
            <b className="text-[13px] font-medium">{c.name}</b>
            {check.isPending ? (
              <InfoBadge info={t("statusInfo.checking")} size="sm" variant="light" color="gray">
                <span className="inline-flex items-center gap-1.5" role="status">
                  <Loader size={10} color="gray" aria-hidden="true" />
                  {t("status.checking")}
                </span>
              </InfoBadge>
            ) : (
              <InfoBadge info={t(`statusInfo.${state}`)} size="sm" variant="dot" color={color}>
                {t(`status.${state}`)}
              </InfoBadge>
            )}
            {setup.kind === "graphql" && (
              <InfoBadge info={t("graphqlInfo")} size="xs" variant="light" color="gray">
                GraphQL
              </InfoBadge>
            )}
          </div>
          <small className="block truncate text-[11px] text-muted">
            {setup.base_url}
            {c.last_used_at && ` · ${t("used", { date: ago(c.last_used_at) })}`}
          </small>
          {c.key && (
            <small className="flex items-center gap-1 text-[11px] text-muted">
              <IconKey size={12} aria-hidden="true" />
              <span className="truncate">{t("keyIn")}</span>
              <Anchor
                component="button"
                type="button"
                size="11px"
                className="truncate"
                onClick={() => c.key && openItem(c.key.id)}
              >
                {c.key.name}
              </Anchor>
            </small>
          )}
          {state === "signIn" && (
            // A sign-in still to do is a step, not something that went wrong.
            <Notice className="mt-1.5" tone={c.status === "sign_in" ? "warn" : "danger"}>
              {t(c.status === "sign_in" ? "account.needed" : "account.refused")}
            </Notice>
          )}
          {state === "error" && (
            <Notice className="mt-1.5">{failure(c.status) ?? t("errors.refused")}</Notice>
          )}
          {c.source_status && (
            <small className="block text-[11px] text-muted">
              {c.source_status === "cut"
                ? t("errors.cut")
                : t("documentFailed", { reason: failure(c.source_status) ?? t("errors.refused") })}
            </small>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {state === "signIn" && (
            <Explained info={tips("api.signIn")}>
              <Button
                size="compact-sm"
                leftSection={<IconLogin2 size={14} aria-hidden="true" />}
                loading={signIn.pending}
                aria-label={t("account.signInOf", { name: c.name })}
                data-info={tips("api.signIn")}
                onClick={() => signIn.go(c.id)}
              >
                {t("account.signIn")}
              </Button>
            </Explained>
          )}
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPencil size={14} aria-hidden="true" />}
            aria-label={t("editOf", { name: c.name })}
            onClick={() => setEditing(true)}
          >
            {t("edit")}
          </Button>
          <Explained info={tips("api.check")}>
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              loading={check.isPending}
              aria-label={t("checkOf", { name: c.name })}
              data-info={tips("api.check")}
              onClick={verify}
            >
              {t("check")}
            </Button>
          </Explained>
          <Tooltip label={t("remove", { name: c.name })}>
            <Button
              size="compact-sm"
              variant="subtle"
              color="red"
              aria-label={t("remove", { name: c.name })}
              loading={remove.isPending}
              onClick={async () => {
                const asked = {
                  message: t("removeConfirm", { name: c.name }),
                  confirmLabel: t("remove", { name: c.name }),
                };
                if (await confirmAction(asked)) remove.mutate(c.id, { onError: notify.error });
              }}
            >
              <IconTrash size={14} aria-hidden="true" />
            </Button>
          </Tooltip>
        </div>
      </div>
      <div className="flex flex-wrap gap-x-8 gap-y-3">
        <Switch
          color="accent"
          label={t("enabled")}
          description={t("enabledHint")}
          checked={c.enabled}
          disabled={update.isPending}
          onChange={(e) => change({ enabled: e.currentTarget.checked })}
        />
        <Switch
          color="accent"
          label={t("changes")}
          description={t("changesHint")}
          checked={c.allow_changes}
          disabled={update.isPending}
          onChange={(e) => change({ allow_changes: e.currentTarget.checked })}
        />
      </div>
      <div>
        {c.operations > 0 ? (
          <Unfold open={open} onToggle={() => setOpen((o) => !o)}>
            {t("operations", { count: c.operations })}
          </Unfold>
        ) : (
          <small className="text-[11px] text-muted">{t("noOperations")}</small>
        )}
        {open && <Operations id={c.id} name={c.name} />}
      </div>
      {editing && <EditApi connection={c} setup={setup} onClose={() => setEditing(false)} />}
    </li>
  );
}

/** What an API can do, as its document says. */
function Operations({ id, name }: { id: string; name: string }) {
  const t = useTranslations("apis");
  const tc = useTranslations();
  const [q, setQ] = useState("");
  const { data, error, isLoading } = useApiOperations(id, q.trim());
  return (
    <div className="mt-2 flex flex-col gap-2">
      <TextInput
        size="xs"
        aria-label={t("searchOf", { name })}
        placeholder={t("search")}
        value={q}
        onChange={(e) => setQ(e.currentTarget.value)}
      />
      {isLoading ? (
        <ListSkeleton rows={3} />
      ) : error ? (
        <Notice role="alert">{errorMessage(error, tc)}</Notice>
      ) : !data?.operations.length ? (
        <Empty>{t("noMatch")}</Empty>
      ) : (
        <>
          <ul
            className="m-0 max-h-80 list-none divide-y divide-line overflow-y-auto p-0"
            aria-label={t("operationsOf", { name })}
          >
            {data.operations.map((o, i) => (
              <OperationLine key={`${o.name}-${i}`} operation={o} />
            ))}
          </ul>
          {data.total > data.operations.length && (
            <p className="m-0 text-[11px] text-muted">
              {t("shown", { shown: data.operations.length, total: data.total })}
            </p>
          )}
        </>
      )}
    </div>
  );
}

function OperationLine({ operation: o }: { operation: ApiOperation }) {
  return (
    <li className="py-2">
      <details>
        <summary className="cursor-pointer text-xs">
          <code className="text-[11px]">{o.method ? `${o.method} ${o.path}` : `${o.kind} ${o.name}`}</code>
          {o.summary && <span className="ml-2 text-muted">{o.summary}</span>}
        </summary>
        <pre className="m-0 mt-2 whitespace-pre-wrap break-words rounded-lg bg-surface-2 p-2 text-[11px]">
          {o.detail}
        </pre>
      </details>
    </li>
  );
}

// ── The key ──────────────────────────────────────────────────────────────────

const needsLogin = (auth: ApiAuth) =>
  auth.as === "basic" ||
  auth.as === "oauth2" ||
  auth.as === "account" ||
  (auth.as === "query" && !!auth.username);

type KeyChoice = { from: "vault" | "new"; item: string | null; username: string; secret: string };
const noKey: KeyChoice = { from: "new", item: null, username: "", secret: "" };

/** The key as the API takes it: an item of the vault, or a new one to save there. */
function keyBody(auth: ApiAuth, k: KeyChoice): { secret_id?: string; key?: ApiKeyInput } {
  if (auth.as === "none") return {};
  if (k.from === "vault") return k.item ? { secret_id: k.item } : {};
  // Left empty, the server says so beside the field: saying "Saved" would leave the old key in place.
  return { key: { secret: k.secret, username: needsLogin(auth) ? k.username : null } };
}

/** The items of the vault that can be sent to an API; `login`: only those with a user name. */
function useKeyOptions(login = false): Option[] {
  const { data: items } = useVaultItems({});
  return (items ?? [])
    .filter((i) => i.kind === "login" || (i.kind === "api_key" && !login))
    .map((i) => ({
      value: i.id,
      label: i.name,
      hint: i.url ?? undefined,
      icon:
        i.kind === "login" ? (
          <IconUserKey size={16} aria-hidden="true" />
        ) : (
          <IconKey size={16} aria-hidden="true" />
        ),
    }));
}

/** What a header can take from the vault: an item, or one of the fields a person added to it. */
function useHeaderOptions(): Option[] {
  const { data: items } = useVaultItems({});
  const extra = new Map((items ?? []).map((i) => [i.id, i.extra]));
  return useKeyOptions().flatMap((o) => [
    o,
    ...(extra.get(o.value) ?? []).map((f) => ({
      ...o,
      value: fieldOf(o.value, f.id),
      label: `${o.label} · ${f.label}`,
    })),
  ]);
}

/** What the user name is, for the services that come with Bragnan. */
const USERNAMES = ["email", "email_token", "user_name", "any"] as const;

function KeyFields({
  auth,
  service,
  value,
  errors,
  onChange,
  current,
}: {
  auth: ApiAuth;
  service?: ApiService | null;
  value: KeyChoice;
  /** The item of the vault that holds the key now. */
  current?: { id: string; name: string } | null;
  errors: Record<string, string>;
  onChange: (k: KeyChoice) => void;
}) {
  const t = useTranslations("apis.key");
  const ta = useTranslations("apis.account");
  const label = useId();
  const login = needsLogin(auth);
  const account = auth.as === "account";
  const callback = useOAuthProviders().data?.callback_url;
  const usable = useKeyOptions(login);
  if (auth.as === "none") return null;
  const said = auth.as === "basic" ? auth.username : null;
  const known = USERNAMES.find((u) => u === said);
  const username =
    auth.as === "oauth2" || account
      ? t("clientId")
      : auth.as === "query"
        ? (auth.username ?? "")
        : known
          ? t(`usernames.${known}`)
          : said || t("username");
  return (
    <div
      className="flex flex-col gap-3 rounded-xl border border-line p-3"
      role="group"
      aria-labelledby={label}
    >
      <div>
        <b id={label} className="text-[13px] font-medium">
          {account ? ta("title") : t("title")}
        </b>
        <p className="m-0 mt-1 text-xs text-muted">{account ? ta("intro") : t("intro")}</p>
        {current && <p className="m-0 mt-1 text-xs">{t("current", { name: current.name })}</p>}
      </div>
      {account && callback && (
        <div className="flex flex-col gap-1">
          <span className="text-xs font-medium">{ta("callback")}</span>
          <CopyLine text={callback} label={ta("callback")} />
        </div>
      )}
      {account && service?.key_url && (
        <KeyPage href={service.key_url}>{ta("make", { name: service.name })}</KeyPage>
      )}
      <SegmentedControl
        aria-labelledby={label}
        value={value.from}
        onChange={(from) => onChange({ ...value, from: from as KeyChoice["from"] })}
        data={[
          { value: "new", label: account ? ta("new") : t("new") },
          { value: "vault", label: t("vault") },
        ]}
      />
      {value.from === "vault" ? (
        <Select
          label={t("item")}
          placeholder={t("choose")}
          nothingFoundMessage={login ? t("noLogin") : t("noItem")}
          value={value.item}
          error={errors.secret_id}
          onChange={(item) => onChange({ ...value, item })}
          data={usable}
        />
      ) : (
        <>
          {login && (
            <TextInput
              label={username}
              autoComplete="off"
              spellCheck={false}
              value={value.username}
              error={errors["key.username"]}
              onChange={(e) => onChange({ ...value, username: e.currentTarget.value })}
            />
          )}
          <PasswordInput
            label={
              auth.as === "oauth2" || account
                ? t("clientSecret")
                : auth.as === "query" && login
                  ? auth.name
                  : t("secret")
            }
            autoComplete="off"
            value={value.secret}
            description={
              account ? ta("savedIn") : current ? t("replaces", { name: current.name }) : t("savedIn")
            }
            error={errors["key.secret"] ?? errors.secret_id}
            onChange={(e) => onChange({ ...value, secret: e.currentTarget.value })}
          />
          {!account && service?.key_url && (
            <KeyPage href={service.key_url}>{t("make", { name: service.name })}</KeyPage>
          )}
        </>
      )}
    </div>
  );
}

/** The page of the service where its keys, or its apps, are made. */
function KeyPage({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Anchor href={href} target="_blank" rel="noopener noreferrer" size="xs">
      <span className="inline-flex items-center gap-1">
        {children}
        <IconExternalLink size={12} aria-hidden="true" />
      </span>
    </Anchor>
  );
}

function ChangesSwitch({
  checked,
  about,
  onChange,
}: {
  checked: boolean;
  /** What it lets happen there, when it is not for the assistant alone. */
  about?: string;
  onChange: (on: boolean) => void;
}) {
  const t = useTranslations("apis");
  return (
    <Switch
      color="accent"
      label={t("changes")}
      description={about ?? t("changesHint")}
      checked={checked}
      onChange={(e) => onChange(e.currentTarget.checked)}
    />
  );
}

// ── Adding and changing ──────────────────────────────────────────────────────

const OTHER = "other";

/** The services by subject, then any other API, always at hand. */
function useServiceOptions(services: ApiService[] | undefined) {
  const t = useTranslations("apis");
  const groups = new Map<string, OptionGroup>();
  for (const s of services ?? []) {
    const name = t(`categories.${s.category as keyof Texts["categories"]}`);
    const group = groups.get(name) ?? { group: name, items: [] };
    group.items.push({
      value: s.id,
      label: s.name,
      hint: t(`services.${s.id as keyof Texts["services"]}`),
      icon: <ServiceMark brand={brandOf(s.id)} name={s.name} />,
    });
    groups.set(name, group);
  }
  return [
    {
      value: OTHER,
      label: t("other"),
      hint: t("otherHint"),
      icon: <IconApi size={18} aria-hidden="true" />,
      always: true,
    },
    ...[...groups.values()].sort((a, b) => a.group.localeCompare(b.group)),
  ];
}

/** The part of a service's address that is the person's own. */
function ServiceAddress({
  service: s,
  value,
  error,
  onChange,
}: {
  service: ApiService;
  value: string;
  error?: string;
  onChange: (v: string) => void;
}) {
  const t = useTranslations("apis");
  if (s.asks === "nothing") return null;
  const [before = "", after = ""] = s.base_url.split("{domain}");
  if (s.choices.length > 0)
    return (
      <Select
        label={t("region")}
        allowDeselect={false}
        value={value || null}
        error={error}
        onChange={(v) => onChange(v ?? "")}
        data={s.choices.map((c) => ({
          value: c,
          label: `${before}${c}${new URL(`https://x${after}`).host.slice(1)}`,
        }))}
      />
    );
  return (
    <TextInput
      label={s.asks === "domain" ? t("domain", { name: s.name }) : t("address")}
      description={
        s.asks === "domain"
          ? t("domainHint", { example: s.base_url.replace("{domain}", "…") })
          : t("addressHint")
      }
      required
      placeholder={s.asks === "domain" ? undefined : "https://"}
      spellCheck={false}
      autoComplete="off"
      value={value}
      error={error}
      onChange={(e) => onChange(e.currentTarget.value)}
    />
  );
}

type Custom = {
  kind: "rest" | "graphql";
  base_url: string;
  /** Only a ready-made service has its key in the body. */
  as: Exclude<ApiAuth["as"], "body">;
  name: string;
  prefix: string;
  authorize_url: string;
  token_url: string;
  scopes: string;
  headers: HeaderRow[];
  docs: "url" | "file";
  openapi_url: string;
  document: string;
  docs_url: string;
  test_path: string;
};

const blank: Custom = {
  kind: "rest",
  base_url: "",
  as: "bearer",
  name: "",
  prefix: "",
  authorize_url: "",
  token_url: "",
  scopes: "",
  headers: [],
  docs: "url",
  openapi_url: "",
  document: "",
  docs_url: "",
  test_path: "",
};

const customOf = (s: ApiSetup): Custom => ({
  ...blank,
  kind: s.kind,
  base_url: s.base_url,
  as: s.auth.as === "body" ? "bearer" : s.auth.as,
  name: s.auth.as === "header" || s.auth.as === "query" ? s.auth.name : "",
  prefix: s.auth.as === "header" ? (s.auth.prefix ?? "") : "",
  authorize_url: s.auth.as === "account" ? s.auth.authorize_url : "",
  token_url: s.auth.as === "oauth2" || s.auth.as === "account" ? s.auth.token_url : "",
  scopes: s.auth.as === "oauth2" || s.auth.as === "account" ? (s.auth.scopes ?? []).join(" ") : "",
  headers: headerRows(s),
  openapi_url: s.openapi_url ?? "",
  docs_url: s.docs_url ?? "",
  test_path: s.test_path ?? "",
});

/** The header as it leaves, but for the key: a word before it is set apart by a space (ADR-0089). */
export const sentHeader = (name: string, prefix: string) =>
  `${name}: ${/[\p{L}\p{N}]$/u.test(prefix) ? `${prefix} ` : prefix}••••`;

function authOf(c: Custom): ApiAuth {
  switch (c.as) {
    case "header":
      return { as: "header", name: c.name.trim(), prefix: c.prefix };
    case "query":
      return { as: "query", name: c.name.trim() };
    case "oauth2":
      return { as: "oauth2", token_url: c.token_url.trim(), scopes: c.scopes.split(/\s+/).filter(Boolean) };
    case "account":
      return {
        as: "account",
        authorize_url: c.authorize_url.trim(),
        token_url: c.token_url.trim(),
        scopes: c.scopes.split(/\s+/).filter(Boolean),
      };
    case "basic":
      return { as: "basic" };
    default:
      return { as: c.as };
  }
}

const setupOf = (c: Custom): ApiSetupInput => ({
  kind: c.kind,
  base_url: c.base_url,
  auth: authOf(c),
  ...headersToSend(c.headers),
  openapi_url: c.kind === "rest" && c.docs === "url" ? c.openapi_url : null,
  document: c.kind === "rest" && c.docs === "file" ? c.document : null,
  docs_url: c.docs_url,
  test_path: c.kind === "rest" ? c.test_path : null,
});

const AUTHS = ["bearer", "header", "query", "basic", "oauth2", "account", "none"] as const;

function CustomFields({
  value: c,
  errors,
  onChange,
}: {
  value: Custom;
  errors: Record<string, string>;
  onChange: (c: Custom) => void;
}) {
  const t = useTranslations("apis");
  const [more, setMore] = useState(c.headers.length > 0 || !!c.docs_url);
  // What is wrong there is never hidden.
  const shown = more || !!errors.headers || !!errors.docs_url;
  const set = (v: Partial<Custom>) => onChange({ ...c, ...v });
  const documented = c.docs === "url" ? c.openapi_url : c.document;
  const vault = useHeaderOptions();
  return (
    <>
      <SegmentedControl
        aria-label={t("kind")}
        value={c.kind}
        onChange={(kind) => set({ kind: kind as Custom["kind"] })}
        data={[
          { value: "rest", label: "REST" },
          { value: "graphql", label: "GraphQL" },
        ]}
      />
      {c.kind === "rest" && (
        <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
          <legend className="mb-1 p-0 text-sm font-medium">{t("document")}</legend>
          <p className="m-0 text-xs text-muted">{t("documentHint")}</p>
          <SegmentedControl
            size="xs"
            aria-label={t("document")}
            value={c.docs}
            onChange={(docs) => set({ docs: docs as Custom["docs"] })}
            data={[
              { value: "url", label: t("documentUrl") },
              { value: "file", label: t("documentFile") },
            ]}
          />
          {c.docs === "url" ? (
            <TextInput
              aria-label={t("documentUrl")}
              type="url"
              placeholder="https://"
              value={c.openapi_url}
              error={errors.openapi_url}
              onChange={(e) => set({ openapi_url: e.currentTarget.value })}
            />
          ) : (
            <Textarea
              aria-label={t("documentFile")}
              placeholder={t("documentPaste")}
              minRows={4}
              maxRows={8}
              autosize
              spellCheck={false}
              classNames={{ input: "font-mono" }}
              value={c.document}
              error={errors.document}
              onChange={(e) => set({ document: e.currentTarget.value })}
            />
          )}
        </fieldset>
      )}
      <TextInput
        label={t("baseUrl")}
        description={c.kind === "graphql" ? t("graphqlHint") : t("baseUrlHint")}
        type="url"
        placeholder="https://"
        required={c.kind === "graphql" || !documented.trim()}
        value={c.base_url}
        error={errors.base_url}
        onChange={(e) => set({ base_url: e.currentTarget.value })}
      />
      <Select
        label={t("auth")}
        allowDeselect={false}
        value={c.as}
        error={errors.auth}
        onChange={(v) => set({ as: AUTHS.find((a) => a === v) ?? "bearer" })}
        data={AUTHS.map((a) => ({ value: a, label: t(`auths.${a}`), hint: t(`authHints.${a}`) }))}
      />
      {(c.as === "header" || c.as === "query") && (
        <div className="grid gap-3 sm:grid-cols-2">
          <TextInput
            label={c.as === "header" ? t("headerName") : t("parameterName")}
            required
            spellCheck={false}
            placeholder={c.as === "header" ? "X-Api-Key" : "api_key"}
            value={c.name}
            onChange={(e) => set({ name: e.currentTarget.value })}
          />
          {c.as === "header" && (
            <TextInput
              label={t("prefix")}
              spellCheck={false}
              placeholder="Bot"
              value={c.prefix}
              onChange={(e) => set({ prefix: e.currentTarget.value })}
            />
          )}
          {c.as === "header" && c.name.trim() && (
            <p className="m-0 text-xs text-muted sm:col-span-2">
              {t("sentLike")} <code className="text-ink">{sentHeader(c.name.trim(), c.prefix)}</code>
            </p>
          )}
        </div>
      )}
      {(c.as === "oauth2" || c.as === "account") && (
        <div className="grid gap-3 sm:grid-cols-2">
          {c.as === "account" && (
            <TextInput
              className="sm:col-span-2"
              label={t("authorizeUrl")}
              description={t("authorizeUrlHint")}
              required
              type="url"
              placeholder="https://"
              value={c.authorize_url}
              onChange={(e) => set({ authorize_url: e.currentTarget.value })}
            />
          )}
          <TextInput
            label={t("tokenUrl")}
            required
            type="url"
            placeholder="https://"
            value={c.token_url}
            onChange={(e) => set({ token_url: e.currentTarget.value })}
          />
          <TextInput
            label={t("scopes")}
            spellCheck={false}
            value={c.scopes}
            onChange={(e) => set({ scopes: e.currentTarget.value })}
          />
        </div>
      )}
      {c.kind === "rest" && (
        <TextInput
          label={t("testPath")}
          description={t("testPathHint")}
          spellCheck={false}
          autoComplete="off"
          placeholder="/users/@me"
          value={c.test_path}
          error={errors.test_path}
          onChange={(e) => set({ test_path: e.currentTarget.value })}
        />
      )}
      <div>
        <Unfold open={shown} onToggle={() => setMore(!shown)}>
          {t("more")}
        </Unfold>
      </div>
      {shown && (
        <>
          <HeaderRows
            rows={c.headers}
            vault={vault}
            error={errors.headers}
            onChange={(headers) => set({ headers })}
          />
          <TextInput
            label={t("docsUrl")}
            type="url"
            placeholder="https://"
            value={c.docs_url}
            error={errors.docs_url}
            onChange={(e) => set({ docs_url: e.currentTarget.value })}
          />
        </>
      )}
    </>
  );
}

const firstAddress = (s: ApiService | undefined) => s?.default_address ?? s?.choices[0] ?? "";

export function AddApi({
  opened,
  start,
  only,
  onAdded,
  onClose,
}: {
  opened: boolean;
  /** Opened for the service of `start` and no other, from the screen that uses it: its title, where its key is, and what changing means there. */
  only?: { title: string; about: string; changes: string };
  /** What an app says of the API it needs (ADR-0139): only the key is left to give. */
  start?: { service?: string; setup?: ApiSetup; name: string; changes: boolean };
  onAdded?: (connection: ApiConnection) => void;
  onClose: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("apis");
  const tc = useTranslations();
  const notify = useNotify();
  const { data: services } = useApiServices();
  const options = useServiceOptions(services);
  const create = useCreateApiConnection();
  const signIn = useSignInThere();
  const [chosen, setChosen] = useState<string | null>(start?.service ?? (start?.setup ? OTHER : null));
  const [name, setName] = useState(start?.name ?? "");
  const [typed, setAddress] = useState<string | null>(null);
  const [custom, setCustom] = useState(start?.setup ? customOf(start.setup) : blank);
  const [key, setKey] = useState(noKey);
  const [changes, setChanges] = useState(start?.changes ?? false);
  const service = services?.find((s) => s.id === chosen);
  const errs = useFieldErrors(create.error, chosen === OTHER);
  const address = typed ?? firstAddress(service);
  const auth = service ? service.auth : authOf(custom);
  const close = () => {
    setChosen(null);
    setName("");
    setAddress(null);
    setCustom(blank);
    setKey(noKey);
    setChanges(false);
    create.reset();
    onClose();
  };
  return (
    <Modal
      opened={opened}
      onClose={close}
      title={only?.title ?? t("add")}
      centered
      size="lg"
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          const setup: ApiSetupInput = service ? { service: service.id, address } : setupOf(custom);
          create.mutate(
            { name, setup, allow_changes: changes, ...keyBody(auth, key) },
            {
              onSuccess: (c) => {
                onAdded?.(c);
                if (waitsForSignIn(c)) return signIn.go(c.id, close);
                notify.saved(t("added", { name: c.name }));
                close();
              },
              onError: (err) => {
                if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
              },
            },
          );
        }}
      >
        {only && <p className="m-0 text-sm text-muted">{only.about}</p>}
        {!only && (
          <Select
            label={t("service")}
            placeholder={t("chooseService")}
            data-autofocus
            allowDeselect={false}
            value={chosen}
            error={errs.service}
            onChange={(v) => {
              setChosen(v);
              setAddress(null);
              setKey(noKey);
              create.reset();
            }}
            data={options}
          />
        )}
        {chosen && (
          <>
            {service ? (
              <ServiceAddress service={service} value={address} error={errs.address} onChange={setAddress} />
            ) : (
              <CustomFields value={custom} errors={errs} onChange={setCustom} />
            )}
            {service && errs.base_url && <Notice role="alert">{errs.base_url}</Notice>}
            <KeyFields auth={auth} service={service} value={key} errors={errs} onChange={setKey} />
            <TextInput
              label={t("name")}
              description={t("nameHint")}
              placeholder={service?.name}
              value={name}
              error={errs.name}
              onChange={(e) => setName(e.currentTarget.value)}
            />
            <ChangesSwitch checked={changes} about={only?.changes} onChange={setChanges} />
            <div className="flex justify-end gap-2">
              <Button variant="default" onClick={close}>
                {tc("common.cancel")}
              </Button>
              <DisabledReason reason={null} info={auth.as === "account" ? tips("api.signIn") : undefined}>
                <Button type="submit" loading={create.isPending || signIn.pending}>
                  {t(auth.as === "account" ? "account.save" : "checkAndAdd")}
                </Button>
              </DisabledReason>
            </div>
          </>
        )}
      </form>
    </Modal>
  );
}

function EditApi({
  connection: c,
  setup,
  onClose,
}: {
  connection: ApiConnection;
  setup: ApiSetup;
  onClose: () => void;
}) {
  const t = useTranslations("apis");
  const tc = useTranslations();
  const notify = useNotify();
  const { data: services } = useApiServices();
  const update = useUpdateApiConnection();
  const signIn = useSignInThere();
  const errs = useFieldErrors(update.error, !setup.service);
  const service = services?.find((s) => s.id === setup.service);
  const [name, setName] = useState(c.name);
  const [address, setAddress] = useState(setup.address ?? "");
  const [custom, setCustom] = useState(() => customOf(setup));
  const kept: KeyChoice = c.key ? { ...noKey, from: "vault", item: c.key.id } : noKey;
  const [key, setKey] = useState(kept);
  const auth = setup.service ? setup.auth : authOf(custom);
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("editOf", { name: c.name })}
      centered
      size="lg"
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          const moved = setup.service
            ? address !== (setup.address ?? "")
            : JSON.stringify(custom) !== JSON.stringify(customOf(setup));
          const body = keyBody(auth, key);
          const sameKey = body.secret_id !== undefined && body.secret_id === c.key?.id;
          update.mutate(
            {
              id: c.id,
              body: {
                name,
                ...(moved
                  ? { setup: setup.service ? { service: setup.service, address } : setupOf(custom) }
                  : {}),
                ...(sameKey && !moved ? {} : body),
              },
            },
            {
              onSuccess: (now) => {
                notify.saved(t("saved"));
                if (now.status === "sign_in" && c.status !== "sign_in") return signIn.go(now.id, onClose);
                onClose();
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
        {setup.service ? (
          service && (
            <ServiceAddress service={service} value={address} error={errs.address} onChange={setAddress} />
          )
        ) : (
          <CustomFields value={custom} errors={errs} onChange={setCustom} />
        )}
        <KeyFields
          auth={auth}
          service={service}
          value={key}
          errors={errs}
          onChange={setKey}
          current={c.key}
        />
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("common.cancel")}
          </Button>
          <Button type="submit" loading={update.isPending || signIn.pending}>
            {t("checkAndSave")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

// ── What the assistant proposes ──────────────────────────────────────────────

/**
 * Under the answer in which the assistant proposed a connection: what it proposes and the decision, then
 * where it stands.
 */
export function ApiReview({ id, proposed }: { id: string; proposed: boolean }) {
  const t = useTranslations("apis");
  const { data } = useApiConnections();
  const openSettings = useUi((s) => s.openSettings);
  if (!data) return null;
  const c = data.find((x) => x.id === id);
  if (c?.proposal)
    return (
      <section aria-label={t("proposed.title")} data-testid="api-review" data-decide="" className="shrink-0">
        <ul className="m-0 list-none p-0">
          <ProposalRow connection={c} />
        </ul>
      </section>
    );
  // Changed without anything to decide (its name, on or off): the answer says it.
  if (!proposed) return null;
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-2xl border border-line bg-bg px-4 py-3 text-sm">
      <span className="words">{c ? t("added", { name: c.name }) : t("proposed.declined")}</span>
      {c && (
        <Button size="compact-xs" variant="light" onClick={() => openSettings("apis")}>
          {t("open")}
        </Button>
      )}
    </div>
  );
}

/** The key a proposal starts with: today's, unless it would go somewhere new. */
const firstKey = (c: ApiConnection): KeyChoice =>
  c.proposal && !c.proposal.new_host && c.key ? { ...noKey, from: "vault", item: c.key.id } : noKey;

/** What is wrong with the address of a proposal, which has no field to say it beside. */
const wrongAddress = (errs: Record<string, string>) => errs.base_url ?? errs.address ?? errs.openapi_url;

/**
 * A proposal in short: where it goes, what it may do there, and the decision at once. The key is asked
 * here, only when one is missing; everything else it proposes is one button away.
 */
function ProposalRow({ connection: c }: { connection: ApiConnection }) {
  const tips = useTranslations("tips");
  const t = useTranslations("apis");
  const locale = useLocale();
  const notify = useNotify();
  const { data: services } = useApiServices();
  const approve = useApproveApiConnection();
  const decline = useDeclineApiConnection();
  const signIn = useSignInThere();
  const errs = useFieldErrors(approve.error, !c.proposal?.setup.service);
  const [reading, setReading] = useState(false);
  const [asking, setAsking] = useState(false);
  const [key, setKey] = useState<KeyChoice>(() => firstKey(c));
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    if (!asking) return;
    // The key to type, with the button under it: on a small screen both open below what is seen.
    form.current?.querySelector<HTMLInputElement>("input:not([type=radio])")?.focus({ preventScroll: true });
    form.current?.querySelector("[type=submit]")?.scrollIntoView({ block: "nearest" });
  }, [asking]);
  const p = c.proposal;
  if (!p) return null;
  const { auth } = p.setup;
  const changes = p.allow_changes || c.allow_changes;
  const accept = () => {
    if (auth.as !== "none" && !asking && !key.item) {
      setAsking(true);
      return;
    }
    approve.mutate(
      { id: c.id, body: { name: c.name, allow_changes: changes, ...keyBody(auth, key) } },
      {
        onSuccess: (now) =>
          waitsForSignIn(now) ? signIn.go(now.id) : notify.saved(t("added", { name: c.name })),
        onError: (err) => {
          if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
          // A key that no longer works is corrected here.
          else if (auth.as !== "none") setAsking(true);
        },
      },
    );
  };
  const address = wrongAddress(errs);
  return (
    <li className="rounded-xl border border-yellow-500/50 bg-surface px-3 py-3">
      <form
        ref={form}
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          accept();
        }}
      >
        <div className="flex items-start gap-3">
          <Mark setup={p.setup} name={c.name} />
          <div className="min-w-0 flex-1">
            <b className="text-[13px] font-medium">{c.name}</b>
            <small className="block break-all text-[11px] text-muted">{p.setup.base_url}</small>
            {p.reason && <p className="m-0 mt-1 text-xs">{p.reason}</p>}
            <p className="m-0 mt-1 text-xs text-muted">{t(changes ? "proposed.writes" : "proposed.reads")}</p>
            {c.setup && <p className="m-0 mt-1 text-xs text-muted">{t("proposed.change")}</p>}
          </div>
        </div>
        {asking && (
          <>
            {p.setup.key_hosts.length > 0 && (
              <p className="m-0 text-xs text-muted">
                {t("proposed.sure", { host: new Intl.ListFormat(locale).format(p.setup.key_hosts) })}
              </p>
            )}
            <KeyFields
              auth={auth}
              service={services?.find((x) => x.id === p.setup.service)}
              value={key}
              errors={errs}
              onChange={setKey}
              current={c.key}
            />
          </>
        )}
        {address && <Notice role="alert">{address}</Notice>}
        <div className="flex flex-wrap items-center gap-2">
          <DisabledReason
            reason={null}
            info={auth.as === "account" && asking ? tips("api.signIn") : undefined}
          >
            <Button
              type="submit"
              size="compact-sm"
              loading={approve.isPending || signIn.pending}
              disabled={decline.isPending}
            >
              {t(auth.as === "account" && asking ? "account.save" : "proposed.accept")}
            </Button>
          </DisabledReason>
          <Explained info={tips("api.read")}>
            <Button size="compact-sm" variant="light" onClick={() => setReading(true)}>
              {t("proposed.read")}
            </Button>
          </Explained>
          <Button
            size="compact-sm"
            variant="default"
            loading={decline.isPending}
            disabled={approve.isPending}
            onClick={() => decline.mutate(c.id, { onError: notify.error })}
          >
            {t("proposed.decline")}
          </Button>
        </div>
      </form>
      {reading && <Approve connection={c} onClose={() => setReading(false)} />}
    </li>
  );
}

/** Everything the assistant proposes, then the person's own decisions: the key, and changes. */
function Approve({ connection: c, onClose }: { connection: ApiConnection; onClose: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("apis");
  const locale = useLocale();
  const tc = useTranslations();
  const notify = useNotify();
  const { data: services } = useApiServices();
  const approve = useApproveApiConnection();
  const signIn = useSignInThere();
  const errs = useFieldErrors(approve.error, !c.proposal?.setup.service);
  const [name, setName] = useState(c.name);
  const [changes, setChanges] = useState(c.allow_changes);
  const [key, setKey] = useState<KeyChoice>(() => firstKey(c));
  const p = c.proposal;
  if (!p) return null;
  const { setup } = p;
  const auth = setup.auth;
  const facts: [string, string][] = [
    [t("sentTo"), setup.base_url],
    [t("auth"), t(`auths.${auth.as}`)],
    ...(auth.as === "header"
      ? ([[t("sentLike"), sentHeader(auth.name, auth.prefix ?? "")]] as [string, string][])
      : []),
    ...(setup.test_path ? ([[t("testedAt"), setup.test_path]] as [string, string][]) : []),
    ...(auth.as === "account" ? ([[t("authorizeUrl"), auth.authorize_url]] as [string, string][]) : []),
    ...(auth.as === "oauth2" || auth.as === "account"
      ? ([[t("tokenUrl"), auth.token_url]] as [string, string][])
      : []),
    ...(auth.as === "account" && auth.scopes?.length
      ? ([[t("account.scopes"), auth.scopes.join(", ")]] as [string, string][])
      : []),
    ...(setup.openapi_url ? ([[t("document"), setup.openapi_url]] as [string, string][]) : []),
    ...(setup.docs_url ? ([[t("docsUrl"), setup.docs_url]] as [string, string][]) : []),
    ...Object.entries(setup.headers),
    ...Object.entries(setup.secret_headers).map(([k, h]): [string, string] => [k, `${h.before ?? ""}••••`]),
  ];
  return (
    <Modal
      opened
      onClose={onClose}
      title={t("proposed.approveOf", { name: c.name })}
      centered
      size="lg"
      closeButtonProps={{ "aria-label": tc("common.close") }}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          approve.mutate(
            { id: c.id, body: { name, allow_changes: changes, ...keyBody(auth, key) } },
            {
              onSuccess: (now) => {
                if (waitsForSignIn(now)) return signIn.go(now.id, onClose);
                notify.saved(t("added", { name }));
                onClose();
              },
              onError: (err) => {
                if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
              },
            },
          );
        }}
      >
        {p.reason && <p className="m-0 text-sm">{p.reason}</p>}
        <dl className="m-0 grid gap-x-4 gap-y-1 text-xs sm:grid-cols-[max-content_1fr]">
          {facts.map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="text-muted">{k}</dt>
              <dd className="m-0 break-all">{v}</dd>
            </div>
          ))}
        </dl>
        {setup.key_hosts.length > 0 && (
          <p className="m-0 text-xs text-muted">
            {t("proposed.sure", { host: new Intl.ListFormat(locale).format(setup.key_hosts) })}
          </p>
        )}
        {wrongAddress(errs) && <Notice role="alert">{wrongAddress(errs)}</Notice>}
        {p.operations.length > 0 && (
          <ul
            className="m-0 max-h-48 list-none divide-y divide-line overflow-y-auto p-0"
            aria-label={t("operationsOf", { name: c.name })}
          >
            {p.operations.map((o, i) => (
              <OperationLine key={`${o.name}-${i}`} operation={o} />
            ))}
          </ul>
        )}
        <TextInput
          label={t("name")}
          required
          value={name}
          error={errs.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <KeyFields
          auth={auth}
          service={services?.find((s) => s.id === setup.service)}
          value={key}
          errors={errs}
          onChange={setKey}
          current={c.key}
        />
        <ChangesSwitch checked={changes} onChange={setChanges} />
        {p.allow_changes && !changes && (
          <p className="m-0 text-xs text-muted">{t("proposed.wantsChanges")}</p>
        )}
        <div className="flex justify-end gap-2">
          <Button variant="default" onClick={onClose}>
            {tc("common.cancel")}
          </Button>
          <DisabledReason reason={null} info={auth.as === "account" ? tips("api.signIn") : undefined}>
            <Button type="submit" loading={approve.isPending || signIn.pending}>
              {t(auth.as === "account" ? "account.save" : "proposed.approve")}
            </Button>
          </DisabledReason>
        </div>
      </form>
    </Modal>
  );
}
