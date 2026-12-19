"use client";

import { Alert, Button, Checkbox, PasswordInput, TextInput } from "@mantine/core";
import {
  IconAlertTriangle,
  IconFileImport,
  IconFileTypeCsv,
  IconPlugConnected,
  IconRefresh,
  IconTrash,
} from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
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
import { useRelativeTime } from "@/lib/time";
import { BrandLogo } from "../../BrandLogo";
import { InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { OpenOption } from "../OptionsSettings";
import { Card, Empty, useNotify } from "../ui";
import { ImportFile, ImportLive } from "./Transfer";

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

/** The password managers Bragnan knows, with the export files each one makes (V-004). */
const MANAGERS = [
  { id: "onepassword", name: "1Password", mark: <BrandLogo brand="onepassword" />, files: ".1pux,.csv" },
  { id: "bitwarden", name: "Bitwarden", mark: <BrandLogo brand="bitwarden" />, files: ".json,.csv" },
  { id: "protonpass", name: "Proton Pass", mark: <BrandLogo brand="proton" />, files: ".zip,.json,.csv" },
  { id: "lastpass", name: "LastPass", mark: <BrandLogo brand="lastpass" />, files: ".csv" },
  { id: "csv", name: null, mark: <IconFileTypeCsv size={18} />, files: ".csv" },
] as const;
type Manager = (typeof MANAGERS)[number];

/**
 * Password managers: the connected ones (ADR-0048), then every one Bragnan can connect to or import
 * from. Of a connected one, Bragnan lists the items and reads a value only when it is used: nothing
 * is stored but names and addresses.
 */
export function Sources({ onImported }: { onImported: () => void }) {
  const t = useTranslations("vault.sources");
  const sources = useVaultSources();
  const list = sources.data ?? [];
  const [open, setOpen] = useState<{ how: "connect" | "serve" | "file"; manager: Manager } | null>(null);
  const close = () => setOpen(null);
  const nameOf = (m: Manager) => m.name ?? t("managers.other");
  const importTitle = (m: Manager) =>
    m.name ? t("managers.importFrom", { name: m.name }) : t("managers.importCsv");
  return (
    <div className="flex flex-col gap-4">
      <Card id="vault-sources" title={t("title")} intro={t("help")}>
        {sources.isSuccess && list.length === 0 && <Empty>{t("empty")}</Empty>}
        {list.map((s) => (
          <SourceRow key={s.id} source={s} />
        ))}
      </Card>
      <Card id="vault-managers" title={t("managers.title")} intro={t("managers.intro")}>
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-labelledby="vault-managers">
          {MANAGERS.map((m) => (
            <li
              key={m.id}
              className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <Mark>{m.mark}</Mark>
              <div className="min-w-[180px] flex-1">
                <span className="block text-sm font-medium text-ink">{nameOf(m)}</span>
                <span className="block text-xs text-muted">{t(`managers.can.${m.id}`)}</span>
              </div>
              <div className="flex flex-wrap gap-2">
                {m.id === "onepassword" && (
                  <Button
                    size="xs"
                    aria-label={t("connectTitle")}
                    leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
                    onClick={() => setOpen({ how: "connect", manager: m })}
                  >
                    {t("connect")}
                  </Button>
                )}
                {m.id === "bitwarden" && (
                  <Button
                    size="xs"
                    variant="default"
                    leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
                    onClick={() => setOpen({ how: "serve", manager: m })}
                  >
                    {t("managers.readServe")}
                  </Button>
                )}
                <Button
                  size="xs"
                  variant="default"
                  aria-label={importTitle(m)}
                  leftSection={<IconFileImport size={14} aria-hidden="true" />}
                  onClick={() => setOpen({ how: "file", manager: m })}
                >
                  {t("managers.importFile")}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      </Card>
      {open?.how === "connect" && (
        <FormModal opened onClose={close} title={t("connectTitle")}>
          <ConnectForm onDone={close} />
        </FormModal>
      )}
      {open?.how === "serve" && (
        <FormModal opened onClose={close} title={t("managers.readServe")}>
          <ImportLive only="bitwarden_serve" onDone={onImported} onCancel={close} />
        </FormModal>
      )}
      {open?.how === "file" && (
        <FormModal opened onClose={close} title={importTitle(open.manager)}>
          <ImportFile
            help={t(`managers.steps.${open.manager.id}`)}
            accept={open.manager.files}
            anyCsv={open.manager.id === "csv"}
            onDone={onImported}
            onCancel={close}
          />
        </FormModal>
      )}
    </div>
  );
}

function Mark({ children }: { children: ReactNode }) {
  return (
    <span
      aria-hidden="true"
      className="grid size-9 shrink-0 place-items-center rounded-lg border border-line bg-bg text-accent"
    >
      {children}
    </span>
  );
}

function SourceRow({ source }: { source: VaultSource }) {
  const t = useTranslations("vault.sources");
  const tl = useTranslations("vault.transfer.live");
  const ago = useRelativeTime();
  const notify = useNotify();
  const sync = useSyncVaultSource();
  const disconnect = useDisconnectVaultSource();
  return (
    <div className="flex flex-col gap-2 rounded-md border border-line p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-medium text-ink">{source.name}</span>
        <InfoBadge info={t("onepasswordInfo")} size="xs" variant="light">
          {t("onepassword")}
        </InfoBadge>
        <span className="text-xs text-muted">{t("items", { count: source.items })}</span>
      </div>
      <span className="truncate text-xs text-muted">{source.url}</span>
      <span className="text-xs text-muted">
        {source.synced_at ? t("synced", { when: ago(source.synced_at) }) : t("neverSynced")}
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
          onClick={async () => {
            const asked = {
              message: t("confirmDisconnect", { name: source.name }),
              confirmLabel: t("disconnect"),
            };
            if (await confirmAction(asked)) disconnect.mutate(source.id, { onError: (e) => notify.error(e) });
          }}
        >
          {t("disconnect")}
        </Button>
      </div>
    </div>
  );
}

function ConnectForm({ onDone }: { onDone: () => void }) {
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

  function lookUp() {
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
          onDone();
        },
        onError: (err) => setError(explain(err)),
      },
    );
  }

  const origins = allowed.data?.private_origins ?? [];
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (vaults?.length) submit();
        else lookUp();
      }}
    >
      <p className="m-0 text-sm text-muted">{t("advice")}</p>
      <TextInput
        label={t("name")}
        required
        maxLength={80}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <TextInput
        data-autofocus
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
      <OpenOption section="network" allow />
      {vaults?.length === 0 && <p className="m-0 text-sm text-muted">{t("noVaults")}</p>}
      {vaults && vaults.length > 0 && (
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
      <FormActions onCancel={onDone}>
        {vaults?.length ? (
          <SubmitButton
            loading={connect.isPending}
            disabled={picked.size === 0 || !name.trim()}
            reason={t("needs")}
          >
            {t("connect")}
          </SubmitButton>
        ) : (
          <SubmitButton
            loading={find.isPending}
            disabled={!url.trim() || !token}
            leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
          >
            {t("findVaults")}
          </SubmitButton>
        )}
      </FormActions>
    </form>
  );
}
