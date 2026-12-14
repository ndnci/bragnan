"use client";

import { Alert, Badge, Button, Checkbox, FileButton, Progress, Switch } from "@mantine/core";
import { IconAlertTriangle, IconFileImport, IconMessages } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAgentImports,
  useCancelAgentImport,
  useConversationMessages,
  useImportedConversations,
  useRunAgentImport,
  useUploadAgentImport,
  type AgentImport,
  type AgentImportChoice,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const STATUS_COLOR: Record<string, string> = {
  previewed: "blue",
  running: "yellow",
  done: "green",
  failed: "red",
  cancelled: "gray",
};

/** Settings → Import (ADR-0055): bring what another assistant knows, after a preview. */
export function ImportSettings() {
  const t = useTranslations("agentImports");
  const format = useFormatter();
  const imports = useAgentImports();
  const [shown, setShown] = useState<string | null>(null);
  const current = imports.data?.find((i) => i.id === shown) ?? imports.data?.[0];

  return (
    <div className="flex flex-col gap-4">
      <Upload onUploaded={setShown} />
      {current?.status === "previewed" && <PreviewCard key={current.id} item={current} />}
      {current && (current.status === "done" || current.status === "failed") && <ReportCard item={current} />}
      {imports.data && imports.data.length > 0 && (
        <Card id="agent-import-history" title={t("history")}>
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {imports.data.map((i) => (
              <li
                key={i.id}
                className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <div className="min-w-0 flex-1">
                  <b className="block text-[13px] font-medium">{t(`platforms.${i.platform}`)}</b>
                  <small className="block truncate text-[11px] text-muted">
                    {[i.file_name, format.relativeTime(new Date(i.created_at))].filter(Boolean).join(" · ")}
                  </small>
                </div>
                <Badge color={STATUS_COLOR[i.status] ?? "gray"} variant="light">
                  {t(`status.${i.status}`)}
                </Badge>
                {i.id !== current?.id && i.status !== "cancelled" && (
                  <Button size="xs" variant="subtle" onClick={() => setShown(i.id)}>
                    {t("show")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </Card>
      )}
      <ImportedConversations />
    </div>
  );
}

function Upload({ onUploaded }: { onUploaded: (id: string) => void }) {
  const t = useTranslations("agentImports");
  const tc = useTranslations();
  const upload = useUploadAgentImport();
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  const choose = (file: File | null) => {
    if (!file) return;
    setError(null);
    setProgress(0);
    upload.mutate(
      { file, onProgress: setProgress },
      {
        onSuccess: (i) => onUploaded(i.id),
        onError: (e) => setError(fieldErrors(e, tc).file ?? errorMessage(e, tc)),
        onSettled: () => setProgress(null),
      },
    );
  };

  return (
    <Card id="agent-import" title={t("title")} intro={t("intro")}>
      <p className="m-0 text-xs text-muted">{t("sources")}</p>
      <div className="flex flex-wrap items-center gap-3">
        <FileButton
          onChange={choose}
          accept=".zip,.tar.gz,.tgz,.tar,application/zip,application/gzip,application/x-tar"
        >
          {(props) => (
            <Button {...props} leftSection={<IconFileImport size={16} />} loading={upload.isPending}>
              {t("choose")}
            </Button>
          )}
        </FileButton>
        {progress !== null && (
          <div className="flex min-w-40 flex-1 flex-col gap-1">
            <Progress value={progress * 100} size="sm" aria-label={t("uploading")} />
            <small className="text-[11px] text-muted">{progress < 1 ? t("uploading") : t("reading")}</small>
          </div>
        )}
      </div>
      {error && (
        <Alert color="red" icon={<IconAlertTriangle size={16} />}>
          {error}
        </Alert>
      )}
    </Card>
  );
}

function Section({ title, count, children }: { title: string; count: number; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-2">
      <h4 className="m-0 flex items-center gap-2 text-[13px] font-semibold">
        {title}
        <Badge size="sm" variant="light" color="gray">
          {count}
        </Badge>
      </h4>
      {children}
    </div>
  );
}

function Paths({ rows }: { rows: { path: string; detail?: string }[] }) {
  return (
    <ul className="m-0 flex list-none flex-col gap-1 p-0">
      {rows.map((r) => (
        <li key={r.path + (r.detail ?? "")} className="flex flex-wrap items-baseline gap-2 text-xs">
          <code className="break-all text-[11px]">{r.path}</code>
          {r.detail && <span className="text-muted">{r.detail}</span>}
        </li>
      ))}
    </ul>
  );
}

function PreviewCard({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports");
  const notify = useNotify();
  const run = useRunAgentImport();
  const cancel = useCancelAgentImport();
  const p = item.preview;
  const platform = t(`platforms.${item.platform}`);
  const [chosen, setChosen] = useState<Record<string, AgentImportChoice>>({});
  const toggle = (id: string, on: boolean) =>
    setChosen((c) => {
      const next = { ...c };
      if (on) next[id] = { id, as_provider: false };
      else delete next[id];
      return next;
    });
  const doc = (d: (typeof p.memory)[number]) => ({
    path: d.path,
    detail: [
      t(`layers.${d.layer}`),
      t("items", { count: d.items }),
      d.withheld > 0 ? t("withheld", { count: d.withheld }) : null,
    ]
      .filter(Boolean)
      .join(" · "),
  });

  return (
    <Card id="agent-import-preview" title={t("preview.title", { platform })} intro={t("preview.intro")}>
      {p.instructions.length > 0 && (
        <Section title={t("preview.instructions")} count={p.instructions.length}>
          <Paths rows={p.instructions.map(doc)} />
        </Section>
      )}
      {p.memory.length > 0 && (
        <Section title={t("preview.memory")} count={p.memory.length}>
          <Paths rows={p.memory.map(doc)} />
        </Section>
      )}
      {p.skills.length > 0 && (
        <Section title={t("preview.skills")} count={p.skills.length}>
          <Paths
            rows={p.skills.map((s) => ({
              path: s.path,
              detail: s.error ? `${t("preview.skillError")}: ${s.error}` : (s.name ?? undefined),
            }))}
          />
        </Section>
      )}
      {p.conversations.length > 0 && (
        <Section
          title={t("preview.conversations")}
          count={p.conversations.reduce((n, c) => n + c.conversations, 0)}
        >
          <Paths
            rows={p.conversations.map((c) => ({
              path: c.path,
              detail: t("conversationsCount", { count: c.conversations, messages: c.messages }),
            }))}
          />
        </Section>
      )}
      {p.secrets.length > 0 && (
        <Section title={t("preview.secrets")} count={p.secrets.length}>
          <p className="m-0 text-xs text-muted">{t("preview.secretsIntro")}</p>
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {p.secrets.map((s) => (
              <li
                key={s.id}
                className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <Checkbox
                  checked={Boolean(chosen[s.id])}
                  onChange={(e) => toggle(s.id, e.currentTarget.checked)}
                  label={
                    <span className="text-[13px]">
                      <b className="font-medium">{s.name}</b> <code className="text-[11px]">{s.masked}</code>
                    </span>
                  }
                  description={`${t(`kinds.${s.kind}`)} · ${s.source}`}
                />
                {s.provider && chosen[s.id] && (
                  <Switch
                    className="ml-8"
                    size="xs"
                    checked={chosen[s.id]?.as_provider ?? false}
                    onChange={(e) => {
                      const on = e.currentTarget.checked;
                      setChosen((c) => ({ ...c, [s.id]: { id: s.id, as_provider: on } }));
                    }}
                    label={t("preview.asProvider", { provider: t(`providers.${s.provider}`) })}
                  />
                )}
                {s.channel && (
                  <small className="ml-8 text-[11px] text-muted">
                    {t("preview.channel", { channel: t(`channels.${s.channel}`) })}
                  </small>
                )}
              </li>
            ))}
          </ul>
        </Section>
      )}
      {p.logins.length > 0 && (
        <Section title={t("preview.logins")} count={p.logins.length}>
          <p className="m-0 text-xs text-muted">{t("preview.loginsIntro")}</p>
          <Paths rows={p.logins.map((n) => ({ path: n.path, detail: t(`reasons.${n.reason}`) }))} />
        </Section>
      )}
      <Section title={t("preview.files", { platform })} count={p.files_total}>
        {p.files_total === 0 ? (
          <Empty>{t("preview.empty")}</Empty>
        ) : (
          <details>
            <summary className="cursor-pointer text-xs text-muted">
              {t("preview.filesSize", { count: p.files_total, size: format_bytes(p.files_bytes) })}
            </summary>
            <div className="mt-2">
              <Paths rows={p.files.map((f) => ({ path: f.path }))} />
              {p.files_total > p.files.length && (
                <small className="text-[11px] text-muted">
                  {t("preview.filesMore", { count: p.files_total - p.files.length })}
                </small>
              )}
            </div>
          </details>
        )}
      </Section>
      {p.not_imported.length > 0 && (
        <Section title={t("preview.notImported")} count={p.not_imported.length}>
          <Paths rows={p.not_imported.map((n) => ({ path: n.path, detail: t(`reasons.${n.reason}`) }))} />
        </Section>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          loading={run.isPending}
          onClick={() =>
            run.mutate(
              { id: item.id, secrets: Object.values(chosen) },
              {
                onSuccess: () => notify.saved(t("report.title", { platform })),
                onError: notify.error,
              },
            )
          }
        >
          {t("preview.run")}
        </Button>
        <Button
          variant="default"
          loading={cancel.isPending}
          disabled={run.isPending}
          onClick={() => cancel.mutate(item.id)}
        >
          {t("preview.cancel")}
        </Button>
      </div>
    </Card>
  );
}

function format_bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 / 1024 / 1024).toFixed(1)} GB`;
}

function ReportCard({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports");
  const r = item.report;
  const platform = t(`platforms.${item.platform}`);
  if (!r) return null;
  const lines = [
    t("report.instructions", { count: r.instructions }),
    t("report.memory", { count: r.memory_items }),
    t("report.skills", { count: r.skills.filter((s) => s.skill_id).length }),
    t("report.conversations", { count: r.conversations, messages: r.messages }),
    t("report.files", { count: r.files_copied, platform }),
  ];
  return (
    <Card id="agent-import-report" title={t("report.title", { platform })}>
      {r.error ? (
        <Alert color="red" icon={<IconAlertTriangle size={16} />}>
          {t("report.failed")}
        </Alert>
      ) : (
        <ul className="m-0 flex list-disc flex-col gap-1 pl-5 text-[13px]">
          {lines.map((l) => (
            <li key={l}>{l}</li>
          ))}
          {r.memory_duplicates + r.conversation_duplicates > 0 && (
            <li>{t("report.duplicates", { count: r.memory_duplicates + r.conversation_duplicates })}</li>
          )}
        </ul>
      )}
      {r.skills.some((s) => s.error) && (
        <Section title={t("report.skillErrors")} count={r.skills.filter((s) => s.error).length}>
          <Paths
            rows={r.skills
              .filter((s) => s.error)
              .map((s) => ({ path: s.path, detail: s.error ?? undefined }))}
          />
        </Section>
      )}
      {r.secrets.length > 0 && (
        <Section title={t("preview.secrets")} count={r.secrets.length}>
          <Paths rows={r.secrets.map((s) => ({ path: s.name, detail: t(`outcomes.${s.outcome}`) }))} />
        </Section>
      )}
      {r.logins.length > 0 && (
        <Section title={t("preview.logins")} count={r.logins.length}>
          <Paths rows={r.logins.map((n) => ({ path: n.path, detail: t(`reasons.${n.reason}`) }))} />
        </Section>
      )}
      {r.not_imported.length > 0 && (
        <Section title={t("preview.notImported")} count={r.not_imported.length}>
          <Paths rows={r.not_imported.map((n) => ({ path: n.path, detail: t(`reasons.${n.reason}`) }))} />
        </Section>
      )}
    </Card>
  );
}

function ImportedConversations() {
  const t = useTranslations("agentImports");
  const list = useImportedConversations();
  const [open, setOpen] = useState<string | null>(null);
  return (
    <Card id="agent-import-conversations" title={t("conversations.title")} intro={t("conversations.intro")}>
      {!list.data && !list.isError ? (
        <ListSkeleton rows={2} />
      ) : !list.data || list.data.length === 0 ? (
        <Empty>{t("conversations.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {list.data.map((c) => (
            <li key={c.id} className="rounded-xl border border-line bg-surface px-3 py-2">
              <button
                type="button"
                className="flex w-full items-center gap-2 bg-transparent p-0 text-start text-[13px]"
                aria-expanded={open === c.id}
                onClick={() => setOpen(open === c.id ? null : c.id)}
              >
                <IconMessages size={16} className="text-accent" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate font-medium">
                  {c.title ?? t("conversations.untitled")}
                </span>
                <Badge size="sm" variant="light">
                  {t(`platforms.${c.imported_from}`)}
                </Badge>
              </button>
              {open === c.id && <Messages id={c.id} />}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function Messages({ id }: { id: string }) {
  const t = useTranslations("agentImports.conversations");
  const messages = useConversationMessages(id);
  if (!messages.data) return <ListSkeleton rows={2} />;
  return (
    <ol className="m-0 mt-3 flex list-none flex-col gap-2 p-0">
      {messages.data.map((m) => (
        <li key={m.id} className={m.role === "user" ? "self-end" : "self-start"}>
          <small className="block text-[11px] text-muted">
            {m.role === "user" ? t("you") : t("assistant")}
          </small>
          <p className="m-0 max-w-prose whitespace-pre-wrap rounded-xl border border-line bg-bg px-3 py-2 text-[13px]">
            {m.content}
          </p>
        </li>
      ))}
    </ol>
  );
}
