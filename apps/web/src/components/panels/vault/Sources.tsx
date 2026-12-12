"use client";

import { Alert, Badge, Button, Checkbox, PasswordInput, TextInput } from "@mantine/core";
import { IconAlertTriangle, IconPlugConnected, IconRefresh, IconTrash } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useConnectVaultSource,
  useDisconnectVaultSource,
  useSyncVaultSource,
  useVaultLiveSources,
  useVaultSources,
  useVaultSourceVaults,
  type VaultSource,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useNotify } from "../ui";

/** Codes a source's last sync, or a connection attempt, can fail with (shared with live import). */
const SOURCE_ERRORS = new Set([
  "not_allowed",
  "unreachable",
  "unauthorized",
  "too_many",
  "too_large",
  "unreadable",
  "invalid",
]);

/**
 * Connected password managers (ADR-0048): Bragnan lists their items and reads a value only when
 * it is used. Nothing from them is stored but names and addresses.
 */
export function Sources() {
  const t = useTranslations("vault.sources");
  const sources = useVaultSources();
  const list = sources.data ?? [];
  return (
    <div className="flex flex-col gap-6">
      <section className="flex flex-col gap-3" aria-labelledby="vault-sources">
        <h3 id="vault-sources" className="m-0 text-base font-semibold text-ink">
          {t("title")}
        </h3>
        <p className="m-0 text-sm text-muted">{t("help")}</p>
        {sources.isSuccess && list.length === 0 && <p className="m-0 text-sm text-muted">{t("empty")}</p>}
        {list.map((s) => (
          <SourceRow key={s.id} source={s} />
        ))}
      </section>
      <ConnectForm />
    </div>
  );
}

function SourceRow({ source }: { source: VaultSource }) {
  const t = useTranslations("vault.sources");
  const tl = useTranslations("vault.transfer.live");
  const format = useFormatter();
  const notify = useNotify();
  const sync = useSyncVaultSource();
  const disconnect = useDisconnectVaultSource();
  return (
    <div className="flex flex-col gap-2 rounded-md border border-line p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-medium text-ink">{source.name}</span>
        <Badge size="xs" variant="light">
          {t("onepassword")}
        </Badge>
        <span className="text-xs text-muted">{t("items", { count: source.items })}</span>
      </div>
      <span className="truncate text-xs text-muted">{source.url}</span>
      <span className="text-xs text-muted">
        {source.synced_at
          ? t("synced", { when: format.relativeTime(new Date(source.synced_at)) })
          : t("neverSynced")}
      </span>
      {source.error && (
        <Alert color="red" variant="light" icon={<IconAlertTriangle size={16} aria-hidden="true" />} p="xs">
          {SOURCE_ERRORS.has(source.error) ? tl(`errors.${source.error}`) : t("failed")}
        </Alert>
      )}
      <div className="flex gap-2">
        <Button
          size="xs"
          variant="default"
          loading={sync.isPending}
          leftSection={<IconRefresh size={14} aria-hidden="true" />}
          onClick={() =>
            sync.mutate(source.id, {
              onSuccess: () => notify.saved(t("syncDone")),
              onError: (e) => notify.error(e),
            })
          }
        >
          {t("sync")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          loading={disconnect.isPending}
          leftSection={<IconTrash size={14} aria-hidden="true" />}
          onClick={() => {
            if (window.confirm(t("confirmDisconnect", { name: source.name })))
              disconnect.mutate(source.id, { onError: (e) => notify.error(e) });
          }}
        >
          {t("disconnect")}
        </Button>
      </div>
    </div>
  );
}

function ConnectForm() {
  const t = useTranslations("vault.sources");
  const tl = useTranslations("vault.transfer.live");
  const tc = useTranslations();
  const notify = useNotify();
  const allowed = useVaultLiveSources();
  const find = useVaultSourceVaults();
  const connect = useConnectVaultSource();
  const [name, setName] = useState("1Password");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [vaults, setVaults] = useState<{ id: string; name: string }[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [error, setError] = useState<string | null>(null);

  function explain(e: unknown): string {
    if (e instanceof ApiError) {
      const field = e.fields.find((f) => f.field === "url" || f.field === "token");
      if (field && SOURCE_ERRORS.has(field.code)) return tl(`errors.${field.code}`);
      if (field?.field === "token") return tl("errors.token");
    }
    return errorMessage(e, tc);
  }

  function lookUp(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setVaults(null);
    setPicked(new Set());
    find.mutate(
      { url: url.trim(), token },
      {
        onSuccess: (list) => {
          setVaults(list);
          if (list.length === 1 && list[0]) setPicked(new Set([list[0].id]));
        },
        onError: (err) => setError(explain(err)),
      },
    );
  }

  function submit() {
    connect.mutate(
      { name: name.trim(), url: url.trim(), token, vault_ids: [...picked] },
      {
        onSuccess: () => {
          notify.saved(t("connected"));
          setToken("");
          setUrl("");
          setVaults(null);
          setPicked(new Set());
        },
        onError: (err) => setError(explain(err)),
      },
    );
  }

  const origins = allowed.data?.private_origins ?? [];
  return (
    <section className="flex flex-col gap-3" aria-labelledby="vault-sources-connect">
      <h3 id="vault-sources-connect" className="m-0 text-base font-semibold text-ink">
        {t("connectTitle")}
      </h3>
      <p className="m-0 text-xs text-muted">{t("advice")}</p>
      <form className="flex flex-col gap-3" onSubmit={lookUp}>
        <TextInput
          size="xs"
          label={t("name")}
          required
          maxLength={80}
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <TextInput
          size="xs"
          label={tl("url")}
          placeholder="https://connect.example.org"
          required
          value={url}
          onChange={(e) => {
            setUrl(e.currentTarget.value);
            setVaults(null);
          }}
          error={error}
        />
        <PasswordInput
          size="xs"
          label={tl("token")}
          autoComplete="off"
          required
          value={token}
          onChange={(e) => {
            setToken(e.currentTarget.value);
            setVaults(null);
          }}
        />
        <p className="m-0 text-xs text-muted">
          {origins.length > 0 ? tl("allowed", { origins: origins.join(", ") }) : tl("publicOnly")}
        </p>
        <Button
          size="xs"
          type="submit"
          variant={vaults ? "default" : "filled"}
          className="self-start"
          loading={find.isPending}
          disabled={!url.trim() || !token}
          leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
        >
          {t("findVaults")}
        </Button>
      </form>
      {vaults && (
        <div className="flex flex-col gap-2">
          {vaults.length === 0 ? (
            <p className="m-0 text-sm text-muted">{t("noVaults")}</p>
          ) : (
            <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
              <legend className="mb-1 text-sm text-ink">{t("pickVaults")}</legend>
              {vaults.map((v) => (
                <Checkbox
                  key={v.id}
                  size="xs"
                  label={v.name}
                  checked={picked.has(v.id)}
                  onChange={(e) => {
                    const next = new Set(picked);
                    if (e.currentTarget.checked) next.add(v.id);
                    else next.delete(v.id);
                    setPicked(next);
                  }}
                />
              ))}
            </fieldset>
          )}
          <Button
            size="xs"
            className="self-start"
            onClick={submit}
            loading={connect.isPending}
            disabled={picked.size === 0 || !name.trim()}
          >
            {t("connect")}
          </Button>
        </div>
      )}
    </section>
  );
}
