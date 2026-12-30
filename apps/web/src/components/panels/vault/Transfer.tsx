"use client";

import {
  Button,
  Checkbox,
  FileInput,
  PasswordInput,
  SegmentedControl,
  Table,
  TextInput,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconDownload, IconFileImport, IconFileTypeCsv, IconPlugConnected } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useExportVault,
  useImportVault,
  useImportVaultLive,
  usePreviewVaultImport,
  usePreviewVaultLiveImport,
  useVaultLiveSources,
  type VaultExportFormat,
  type VaultImportPreview,
} from "@/lib/api";
import { errorMessage, fieldErrors, saidHere } from "@/lib/errors";
import { BrandLogo } from "../../BrandLogo";
import { InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { OpenOption } from "../OptionsSettings";
import { Card, useNotify } from "../ui";
import { cardLabel, KindIcon } from "./kinds";
import { Select } from "../../Select";

const withLogo = (brand: "bitwarden" | "onepassword", name: string) => (
  <span className="inline-flex items-center gap-1.5">
    <BrandLogo brand={brand} size={14} />
    {name}
  </span>
);

const MAX_BYTES = 10 * 1024 * 1024;

/** Base64 of a file's bytes, in chunks so large files do not overflow the call stack. */
async function toBase64(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

/** Import from another password manager, and export the person's own items (V-004). */
export function Transfer({ onDone }: { onDone: () => void }) {
  const t = useTranslations("vault.transfer");
  const [open, setOpen] = useState<"file" | "live" | "export" | null>(null);
  const close = () => setOpen(null);
  return (
    <div className="flex flex-col gap-4">
      <Card id="vault-import" title={t("importTitle")} intro={t("importHelp")}>
        <div className="flex flex-wrap gap-2">
          <Button
            size="xs"
            leftSection={<IconFileImport size={14} aria-hidden="true" />}
            onClick={() => setOpen("file")}
          >
            {t("importFile")}
          </Button>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
            onClick={() => setOpen("live")}
          >
            {t("live.title")}
          </Button>
        </div>
        <p className="m-0 text-xs text-muted">{t("syncLater")}</p>
      </Card>
      <Card
        id="vault-export"
        title={t("exportTitle")}
        intro={t("exportHelp")}
        actions={
          <Button
            size="xs"
            leftSection={<IconDownload size={14} aria-hidden="true" />}
            onClick={() => setOpen("export")}
          >
            {t("export")}
          </Button>
        }
      />
      <FormModal opened={open === "file"} onClose={close} title={t("importTitle")}>
        <ImportFile onDone={onDone} onCancel={close} />
      </FormModal>
      <FormModal opened={open === "live"} onClose={close} title={t("live.title")}>
        <ImportLive onDone={onDone} onCancel={close} />
      </FormModal>
      <FormModal opened={open === "export"} onClose={close} title={t("exportTitle")}>
        <ExportForm onDone={close} />
      </FormModal>
    </div>
  );
}

/** Import from an export file: every manager's, or one manager's with its own help and file types. */
export function ImportFile({
  help,
  accept = ".json,.csv,.1pux,.zip",
  anyCsv = false,
  onDone,
  onCancel,
}: {
  help?: string;
  accept?: string;
  /** The file comes from a manager Bragnan does not know: do not name the layout it was read as. */
  anyCsv?: boolean;
  onDone: () => void;
  onCancel: () => void;
}) {
  const t = useTranslations("vault.transfer");
  const tc = useTranslations();
  const notify = useNotify();
  const preview = usePreviewVaultImport();
  const run = useImportVault();
  const [file, setFile] = useState<File | null>(null);
  const [data, setData] = useState<string | null>(null);
  const [result, setResult] = useState<VaultImportPreview | null>(null);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [error, setError] = useState<string | null>(null);

  async function choose(f: File | null) {
    setFile(f);
    setResult(null);
    setData(null);
    setError(null);
    if (!f) return;
    if (f.size > MAX_BYTES) {
      setError(tc("errors.fields.too_large"));
      return;
    }
    const encoded = await toBase64(f);
    preview.mutate(
      { data: encoded },
      {
        onSuccess: (p) => {
          setData(encoded);
          setResult(p);
          setPicked(newOnly(p));
        },
        onError: (e) => setError(fieldErrors(e, tc).file ?? errorMessage(e, tc)),
      },
    );
  }

  function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!data || !result) return;
    run.mutate(
      { data, format: result.format, indices: [...picked].sort((a, b) => a - b) },
      {
        onSuccess: (r) => {
          notify.saved(t("imported", { count: r.created }));
          onDone();
        },
        onError: (e) => notify.error(e),
      },
    );
  }

  const items = result?.items ?? [];

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <p className="m-0 text-sm text-muted">{help ?? t("importHelp")}</p>
      <FileInput
        label={t("file")}
        placeholder={t("filePlaceholder")}
        accept={accept}
        clearable
        clearButtonProps={{ "aria-label": t("clearFile") }}
        value={file}
        onChange={(f) => void choose(f)}
        error={error}
        leftSection={<IconFileImport size={14} aria-hidden="true" />}
      />
      <Alert variant="light" color="yellow">
        {t("plainWarning")}
      </Alert>
      {preview.isPending && <p className="m-0 text-sm text-muted">{t("reading")}</p>}
      {result && (
        <p className="m-0 text-sm text-ink">
          {anyCsv
            ? t("live.found", { count: items.length })
            : t("found", { count: items.length, format: t(`formats.${result.format}`) })}
          {result.skipped > 0 && ` ${t("skipped", { count: result.skipped })}`}
        </p>
      )}
      {items.length > 0 && (
        <PreviewTable items={items} picked={picked} setPicked={setPicked} label={t("previewTable")} />
      )}
      <FormActions onCancel={onCancel}>
        {items.length > 0 && (
          <SubmitButton loading={run.isPending} disabled={picked.size === 0} reason={t("needs")}>
            {t("importButton", { count: picked.size })}
          </SubmitButton>
        )}
      </FormActions>
    </form>
  );
}

export type LiveKind = "1password_connect" | "bitwarden_serve";
const LIVE_ERRORS = new Set([
  "not_allowed",
  "unreachable",
  "unauthorized",
  "locked",
  "too_many",
  "too_large",
  "unreadable",
  "invalid",
]);

/**
 * Reads a running password manager instead of a file (V-004b): the given one, or the one the person
 * picks. Read-only; the address and the token are not kept.
 */
export function ImportLive({
  only,
  onDone,
  onCancel,
}: {
  only?: LiveKind;
  onDone: () => void;
  onCancel: () => void;
}) {
  const t = useTranslations("vault.transfer");
  const tl = useTranslations("vault.transfer.live");
  const tc = useTranslations();
  const notify = useNotify();
  const sources = useVaultLiveSources();
  const preview = usePreviewVaultLiveImport();
  const run = useImportVaultLive();
  const [source, setSource] = useState<LiveKind>(only ?? "bitwarden_serve");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [result, setResult] = useState<VaultImportPreview | null>(null);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [error, setError] = useState<string | null>(null);

  function explain(e: unknown): string {
    saidHere(e);
    if (e instanceof ApiError) {
      const field = e.fields.find((f) => f.field === "url" || f.field === "token");
      if (field?.field === "token") return tl("errors.token");
      if (field && LIVE_ERRORS.has(field.code)) return tl(`errors.${field.code}`);
    }
    return errorMessage(e, tc);
  }

  function reset() {
    setResult(null);
    setPicked(new Set());
    setError(null);
  }

  function read() {
    reset();
    preview.mutate(
      { source, url: url.trim(), token: source === "1password_connect" ? token : null },
      {
        onSuccess: (p) => {
          setResult(p);
          setPicked(newOnly(p));
        },
        onError: (err) => setError(explain(err)),
      },
    );
  }

  function submit() {
    if (!result?.snapshot) return;
    run.mutate(
      {
        source,
        url: url.trim(),
        token: source === "1password_connect" ? token : null,
        indices: [...picked].sort((a, b) => a - b),
        snapshot: result.snapshot,
      },
      {
        onSuccess: (r) => {
          notify.saved(t("imported", { count: r.created }));
          onDone();
        },
        onError: (err) => {
          if (err instanceof ApiError && err.code === "conflict") {
            saidHere(err);
            reset();
            setError(tl("changed"));
          } else {
            notify.error(err);
          }
        },
      },
    );
  }

  const origins = sources.data?.private_origins ?? [];
  const items = result?.items ?? [];
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (items.length > 0) submit();
        else read();
      }}
    >
      <p className="m-0 text-sm text-muted">{tl("help")}</p>
      {!only && (
        <SegmentedControl
          size="xs"
          className="self-start"
          value={source}
          onChange={(v) => {
            setSource(v as LiveKind);
            reset();
          }}
          data={[
            { value: "bitwarden_serve", label: withLogo("bitwarden", tl("bitwarden")) },
            { value: "1password_connect", label: withLogo("onepassword", tl("onepassword")) },
          ]}
        />
      )}
      <p className="m-0 text-xs text-muted">
        {source === "bitwarden_serve" ? tl("bitwardenHelp") : tl("onepasswordHelp")}
      </p>
      <TextInput
        label={tl("url")}
        placeholder={source === "bitwarden_serve" ? "http://127.0.0.1:8087" : "https://connect.example.org"}
        required
        value={url}
        onChange={(e) => {
          setUrl(e.currentTarget.value);
          reset();
        }}
        error={error}
      />
      {source === "1password_connect" && (
        <PasswordInput
          label={tl("token")}
          autoComplete="off"
          required
          value={token}
          onChange={(e) => {
            setToken(e.currentTarget.value);
            reset();
          }}
        />
      )}
      <p className="m-0 text-xs text-muted">
        {origins.length > 0 ? tl("allowed", { origins: origins.join(", ") }) : tl("publicOnly")}
      </p>
      <OpenOption section="network" allow />
      {result && (
        <p className="m-0 text-sm text-ink">
          {tl("found", { count: items.length })}
          {result.skipped > 0 && ` ${t("skipped", { count: result.skipped })}`}
        </p>
      )}
      {items.length > 0 && (
        <PreviewTable items={items} picked={picked} setPicked={setPicked} label={tl("previewTable")} />
      )}
      <FormActions onCancel={onCancel}>
        {items.length > 0 ? (
          <SubmitButton loading={run.isPending} disabled={picked.size === 0} reason={t("needs")}>
            {t("importButton", { count: picked.size })}
          </SubmitButton>
        ) : (
          <SubmitButton
            loading={preview.isPending}
            disabled={!url.trim() || (source === "1password_connect" && !token)}
            leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
          >
            {tl("read")}
          </SubmitButton>
        )}
      </FormActions>
    </form>
  );
}

/** Indexes of the items that are neither in the vault already nor repeated. */
function newOnly(p: VaultImportPreview): Set<number> {
  return new Set(p.items.filter((i) => !i.duplicate_of && !i.repeated).map((i) => i.index));
}

/** What an import would create, with a checkbox per item (never a secret). */
function PreviewTable({
  items,
  picked,
  setPicked,
  label,
}: {
  items: VaultImportPreview["items"];
  picked: Set<number>;
  setPicked: (update: (prev: Set<number>) => Set<number>) => void;
  label: string;
}) {
  const t = useTranslations("vault.transfer");
  const tv = useTranslations("vault");
  const all = items.length > 0 && picked.size === items.length;
  function toggle(index: number, on: boolean) {
    setPicked((prev) => {
      const next = new Set(prev);
      if (on) next.add(index);
      else next.delete(index);
      return next;
    });
  }
  return (
    <div className="max-h-[360px] overflow-auto rounded-xl border border-line">
      <Table highlightOnHover verticalSpacing={6} aria-label={label}>
        <Table.Thead>
          <Table.Tr>
            <Table.Th className="w-8">
              <Checkbox
                size="xs"
                aria-label={t("selectAll")}
                checked={all}
                indeterminate={picked.size > 0 && !all}
                onChange={(e) =>
                  setPicked(() => (e.currentTarget.checked ? new Set(items.map((i) => i.index)) : new Set()))
                }
              />
            </Table.Th>
            <Table.Th>{t("name")}</Table.Th>
            <Table.Th>{t("details")}</Table.Th>
          </Table.Tr>
        </Table.Thead>
        <Table.Tbody>
          {items.map((i) => (
            <Table.Tr key={i.index}>
              <Table.Td>
                <Checkbox
                  size="xs"
                  aria-label={t("include", { name: i.name })}
                  checked={picked.has(i.index)}
                  onChange={(e) => toggle(i.index, e.currentTarget.checked)}
                />
              </Table.Td>
              <Table.Td>
                <span className="flex items-center gap-2">
                  <span className="text-accent">
                    <KindIcon kind={i.kind} network={i.card?.brand} />
                  </span>
                  <span className="flex min-w-0 flex-col">
                    <span className="truncate text-sm text-ink">{i.name}</span>
                    {(i.username || i.url || i.card) && (
                      <span className="truncate text-xs text-muted">
                        {[i.username, i.url, cardLabel(i.card, tv(`brands.${i.card?.brand ?? "card"}`))]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    )}
                  </span>
                </span>
              </Table.Td>
              <Table.Td>
                <span className="flex flex-wrap gap-1">
                  {i.duplicate_of && (
                    <InfoBadge info={t("duplicateInfo")} size="xs" color="yellow" variant="light">
                      {t("duplicate")}
                    </InfoBadge>
                  )}
                  {i.repeated && (
                    <InfoBadge info={t("repeatedInfo")} size="xs" color="yellow" variant="light">
                      {t("repeated")}
                    </InfoBadge>
                  )}
                  {i.has_totp && (
                    <InfoBadge info={t("hasCodeInfo")} size="xs" variant="light">
                      {t("hasCode")}
                    </InfoBadge>
                  )}
                  {i.notes.includes("totp_dropped") && (
                    <InfoBadge info={t("codeDroppedInfo")} size="xs" color="red" variant="light">
                      {t("codeDropped")}
                    </InfoBadge>
                  )}
                  {i.notes.includes("extra_dropped") && (
                    <InfoBadge info={t("extraDroppedInfo")} size="xs" color="yellow" variant="light">
                      {t("extraDropped")}
                    </InfoBadge>
                  )}
                </span>
              </Table.Td>
            </Table.Tr>
          ))}
        </Table.Tbody>
      </Table>
    </div>
  );
}

function ExportForm({ onDone }: { onDone: () => void }) {
  const t = useTranslations("vault.transfer");
  const tc = useTranslations();
  const notify = useNotify();
  const run = useExportVault();
  const [format, setFormat] = useState<VaultExportFormat>("bitwarden_json");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);

  function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    run.mutate(
      { format, password },
      {
        onSuccess: (text) => {
          const csv = format === "csv";
          const blob = new Blob([text], { type: csv ? "text/csv" : "application/json" });
          const url = URL.createObjectURL(blob);
          const a = document.createElement("a");
          a.href = url;
          a.download = csv ? "bragnan-vault.csv" : "bragnan-vault.json";
          a.click();
          URL.revokeObjectURL(url);
          notify.saved(t("exported"));
          onDone();
        },
        onError: (err) => setError(fieldErrors(err, tc).password ?? errorMessage(err, tc)),
      },
    );
  }

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <p className="m-0 text-sm text-muted">{t("exportHelp")}</p>
      <Alert variant="light" color="yellow">
        {t("exportWarning")}
      </Alert>
      <Select
        label={t("format")}
        allowDeselect={false}
        value={format}
        onChange={(v) => v && setFormat(v)}
        data={[
          {
            value: "bitwarden_json",
            label: t("formats.bitwarden_json"),
            icon: <BrandLogo brand="bitwarden" />,
          },
          {
            value: "csv",
            label: t("formats.csv"),
            icon: <IconFileTypeCsv size={18} stroke={1.6} aria-hidden="true" />,
          },
        ]}
      />
      <PasswordInput
        label={t("password")}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={error}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton
          loading={run.isPending}
          disabled={!password}
          leftSection={<IconDownload size={14} aria-hidden="true" />}
        >
          {t("exportButton")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
