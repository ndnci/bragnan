"use client";

import {
  Badge,
  Button,
  Checkbox,
  FileButton,
  NumberInput,
  Progress,
  SegmentedControl,
  Switch,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArchive,
  IconBrain,
  IconDownload,
  IconKey,
  IconFileImport,
  IconListDetails,
  IconTrash,
} from "@tabler/icons-react";
import {
  advisedWay,
  isPicked,
  pick,
  pickedIds,
  pickOnly,
  type Better as Proposal,
  type Picks,
} from "@bragnan/client/imports";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { assistantBrands } from "@/lib/brands";
import {
  useAgentImportDigest,
  useAgentImportRemotes,
  useAgentImports,
  useCancelAgentImport,
  useDeleteAgentImportArchive,
  useRunAgentImport,
  useUploadAgentImport,
  type AgentImport,
  type AgentImportChoice,
  type AgentImportDigestChoice,
  type AgentImportPart,
} from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import {
  cardsOfPreview,
  cardsOfReport,
  costOf,
  IMPORT_PARTS,
  isPart,
  priceOf,
  type ImportPlace,
} from "@/lib/importCards";
import { useUi, usePanelRoute } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { ServiceMark } from "../BrandLogo";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason, InfoBadge } from "../Explain";
import { BetterAfter, BetterBefore } from "./agentImport/Better";
import { FolderChoice } from "./agentImport/FolderChoice";
import { ImportCards, useFileSize } from "./agentImport/ImportCards";
import { ImportedConversations } from "./agentImport/ImportedConversations";
import { Counted, ImportProgress, ProgressLine } from "./agentImport/ImportProgress";
import { LookedAt, useLooks } from "./agentImport/LookedAt";
import { NotUndone, UndoButton, UndoneImport } from "./agentImport/UndoImport";
import { describeRhythm } from "./automations/describe";
import { SshImport } from "./ImportSsh";
import { Select } from "../Select";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const STATUS_COLOR: Record<string, string> = {
  previewed: "blue",
  running: "yellow",
  done: "green",
  failed: "red",
  cancelled: "gray",
  undoing: "yellow",
  undone: "gray",
};

const NOT_READ: AgentImportDigestChoice = { documents: false, files: false, conversations: 0 };

/** What the person chose of an import. */
interface Wanted {
  secrets: AgentImportChoice[];
  digest: AgentImportDigestChoice;
  skip: AgentImportPart[];
  /** Where its own folder is made; `Imports` without one. */
  folder?: string | null;
  /** What Bragnan is asked once it is done. */
  then?: string | null;
  /** What it does itself instead of what the other assistant used, by id. */
  proposals?: string[];
}

/** My Bragnan → Import (ADR-0055, ADR-0135): bring what another assistant knows, after seeing all of it. */
export function ImportSettings() {
  const t = useTranslations("agentImports");
  const ago = useRelativeTime();
  const notify = useNotify();
  const imports = useAgentImports();
  const run = useRunAgentImport();
  const { view, entry } = usePanelRoute("account");
  const [shown, setShown] = useState<string | null>(null);
  const [steps, setSteps] = useState(false);
  const current = imports.data?.find((i) => i.id === shown) ?? imports.data?.[0];
  const looks = useLooks();
  // What the assistant brings from a server comes while the person looks at this screen.
  const remotes = useAgentImportRemotes();
  const brought = remotes.data?.find((r) => r.import_id)?.import_id;
  const { refetch } = imports;
  useEffect(() => {
    if (brought) void refetch();
  }, [brought, refetch]);
  /** It is here: Bragnan looks at it while the person does. It can be asked again when that fails. */
  const uploaded = (item: AgentImport) => {
    setShown(item.id);
    if (looks.offered) looks.ask(item);
  };
  const start = (item: AgentImport, wanted: Wanted) =>
    run.mutate(
      { id: item.id, ...wanted },
      {
        onSuccess: () => {
          setShown(item.id);
          setSteps(true);
        },
        onError: notify.error,
      },
    );
  const again = (item: AgentImport) =>
    start(item, { secrets: [], skip: [], digest: NOT_READ, ...item.asked });
  /** More of the same archive: what stays aside is `skip`. A reading that was stopped stays so. */
  const more = (item: AgentImport, secrets: AgentImportChoice[], skip: AgentImportPart[]) =>
    start(item, {
      ...item.asked,
      secrets: [...(item.asked?.secrets ?? []), ...secrets],
      digest: item.digest.status === "cancelled" ? NOT_READ : (item.asked?.digest ?? NOT_READ),
      skip,
    });
  const leftOut = (item: AgentImport) => (item.report?.left_out ?? []).map((l) => l.part);
  const alsoImport = (item: AgentImport, part: AgentImportPart) =>
    more(
      item,
      [],
      leftOut(item).filter((p) => p !== part),
    );
  const alsoKeep = (item: AgentImport, secrets: AgentImportChoice[]) => more(item, secrets, leftOut(item));

  return (
    <div className="flex flex-col gap-4">
      <Upload onUploaded={uploaded} />
      {current?.status === "previewed" && (
        <PreviewCard
          key={current.id}
          item={current}
          starting={run.isPending}
          onStart={(wanted) => start(current, wanted)}
        />
      )}
      {current?.status === "running" && (
        <Card
          id="agent-import-running"
          title={t("steps.title", { platform: t(`platforms.${current.platform}`) })}
          intro={t("steps.closable")}
          actions={<StepsButton onClick={() => setSteps(true)} />}
        >
          <ProgressLine item={current} />
        </Card>
      )}
      {current && (current.status === "done" || current.status === "failed") && (
        <ReportCard
          item={current}
          onSteps={() => setSteps(true)}
          onAlso={(part) => alsoImport(current, part)}
          onKeys={(secrets) => alsoKeep(current, secrets)}
          onRetry={() => again(current)}
          retrying={run.isPending}
        />
      )}
      {current && (current.status === "undoing" || current.status === "undone") && (
        <UndoneImport item={current} onAgain={() => again(current)} starting={run.isPending} />
      )}
      {current && current.steps.length > 0 && !["undoing", "undone"].includes(current.status) && (
        <ImportProgress
          item={current}
          opened={steps}
          onClose={() => setSteps(false)}
          onRetry={() => again(current)}
          retrying={run.isPending}
        />
      )}
      {current && current.digest.status !== "none" && !["undoing", "undone"].includes(current.status) && (
        <DigestCard item={current} />
      )}
      {imports.data && imports.data.length > 0 && (
        <Card id="agent-import-history" title={t("history")}>
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {imports.data.map((i) => (
              <li
                key={i.id}
                className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <ServiceMark
                  brand={assistantBrands[i.platform]}
                  name={t(`platforms.${i.platform}`)}
                  size={20}
                />
                <div className="min-w-0 flex-1">
                  <b className="block text-[13px] font-medium">{t(`platforms.${i.platform}`)}</b>
                  <small className="block truncate text-[11px] text-muted">
                    {[i.file_name, ago(i.created_at)].filter(Boolean).join(" · ")}
                  </small>
                </div>
                <InfoBadge
                  info={t(`statusInfo.${i.status}`)}
                  color={STATUS_COLOR[i.status] ?? "gray"}
                  variant="light"
                >
                  {t(`status.${i.status}`)}
                </InfoBadge>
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
      <ImportedConversations opened={view === "conversations" ? entry : undefined} />
    </div>
  );
}

function StepsButton({ onClick }: { onClick: () => void }) {
  const t = useTranslations("agentImports.steps");
  return (
    <Button size="xs" variant="default" leftSection={<IconListDetails size={14} />} onClick={onClick}>
      {t("show")}
    </Button>
  );
}

function Upload({ onUploaded }: { onUploaded: (item: AgentImport) => void }) {
  const t = useTranslations("agentImports");
  const tc = useTranslations();
  const upload = useUploadAgentImport();
  const { section, view } = usePanelRoute("account");
  const go = useUi((s) => s.go);
  const method = view === "ssh" ? "ssh" : "archive";
  const setMethod = (to: "archive" | "ssh") =>
    go({ panel: "account", section, view: to === "ssh" ? "ssh" : undefined });
  const [from, setFrom] = useState<string | null>(null);
  const advised = advisedWay(from);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  const choose = (file: File | null) => {
    if (!file) return;
    setError(null);
    setProgress(0);
    upload.mutate(
      { file, onProgress: setProgress },
      {
        onSuccess: onUploaded,
        onError: (e) => setError(fieldErrors(e, tc).file ?? errorMessage(e, tc)),
        onSettled: () => setProgress(null),
      },
    );
  };

  const way = (id: "archive" | "ssh") => (
    <span className="inline-flex flex-wrap items-center justify-center gap-x-2 gap-y-1">
      {t(`methods.${id}`)}
      {advised === id && (
        <InfoBadge
          size="xs"
          className="shrink-0"
          color="violet"
          variant="light"
          info={
            id === "ssh"
              ? t("advised.ssh")
              : t("advised.archive", { platform: t(`platforms.${from ?? "other"}`) })
          }
        >
          {t("better.advised")}
        </InfoBadge>
      )}
    </span>
  );

  return (
    <Card id="agent-import" title={t("title")} intro={t("intro")}>
      <SegmentedControl
        data-views
        className="self-start"
        // As wide as its own words, the mark under them where there is no room beside.
        styles={{
          control: { flex: "1 1 auto" },
          label: { height: "100%", overflow: "visible", whiteSpace: "normal" },
        }}
        value={method}
        onChange={(v) => setMethod(v === "ssh" ? "ssh" : "archive")}
        data={[
          { value: "archive", label: way("archive") },
          { value: "ssh", label: way("ssh") },
        ]}
      />
      {method === "ssh" ? (
        <SshImport onFetched={onUploaded} />
      ) : (
        <>
          <p className="m-0 text-xs text-muted">{t("sources")}</p>
          <WhereItIs from={from} onFrom={setFrom} />
          <div className="flex flex-wrap items-center gap-3">
            <FileButton
              onChange={choose}
              accept=".zip,.tar.gz,.tgz,.tar,.json,.jsonl,.db,.sqlite,.sqlite3,application/zip,application/gzip,application/x-tar,application/json"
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
                <small className="text-[11px] text-muted">
                  {progress < 1 ? t("uploading") : t("reading")}
                </small>
              </div>
            )}
          </div>
          {error && <Alert color="red">{error}</Alert>}
        </>
      )}
    </Card>
  );
}

/** Where the assistant one comes from keeps its data, or gives it. Only to help: an archive says itself what it is. */
function WhereItIs({ from, onFrom }: { from: string | null; onFrom: (from: string | null) => void }) {
  const t = useTranslations("agentImports");
  const platforms = Object.entries(assistantBrands);
  return (
    <div className="flex max-w-xl flex-col gap-2">
      <Select
        label={t("from")}
        description={t("fromHint")}
        value={from}
        onChange={onFrom}
        clearable
        data={platforms.map(([id, brand]) => ({
          value: id,
          label: t(`platforms.${id}`),
          icon: <ServiceMark brand={brand} name={t(`platforms.${id}`)} size={18} />,
        }))}
      />
      {from && (
        <p className="m-0 rounded-xl border border-line bg-surface px-3 py-2 text-[13px]" aria-live="polite">
          {t(`how.${from}`)}
        </p>
      )}
    </div>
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

/** What it ran without a model: Bragnan writes them again (ADR-0233). */
function Programs({ programs }: { programs: AgentImport["preview"]["programs"] }) {
  const t = useTranslations("agentImports.preview");
  const said = useTranslations("automations");
  return (
    <ul className="m-0 flex list-none flex-col gap-1 p-0">
      {programs.map((p, i) => (
        <li key={i} className="flex flex-wrap items-baseline gap-2 text-[13px]">
          <span className="font-medium">{p.name}</span>
          {p.rhythm && <span className="text-xs text-muted">{describeRhythm(p.rhythm, said)}</span>}
          <code className="break-all text-[11px] text-muted">{p.command}</code>
          {!p.was_on && <small className="text-[11px] text-muted">{t("programOff")}</small>}
        </li>
      ))}
    </ul>
  );
}

/** What one of the cards holds, by name. */
function Held({ item, place }: { item: AgentImport; place: ImportPlace }) {
  const t = useTranslations("agentImports");
  const said = useTranslations("automations");
  const size = useFileSize();
  const p = item.preview;
  const reasons = (rows: typeof p.logins) => (
    <Paths rows={rows.map((n) => ({ path: n.path, detail: t(`reasons.${n.reason}`) }))} />
  );
  const doc = (d: (typeof p.memory)[number]) => ({ path: d.path, detail: t(`layers.${d.layer}`) });
  switch (place) {
    case "memory":
      return (
        <>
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
        </>
      );
    case "conversations":
      return (
        <>
          <p className="m-0 text-xs text-muted">{t("preview.conversationsIntro")}</p>
          <Paths
            rows={p.conversations.map((c) => ({
              path: c.path,
              detail: [
                t("conversationsCount", { count: c.conversations + c.branches, messages: c.messages }),
                c.records > c.conversations + c.branches + c.helpers + c.automations &&
                  t("preview.joined", { count: c.records }),
                c.helpers > 0 && t("preview.helpers", { count: c.helpers }),
                c.automations > 0 && t("preview.itself", { count: c.automations }),
              ]
                .filter(Boolean)
                .join(" · "),
            }))}
          />
        </>
      );
    case "people":
      return <p className="m-0 text-xs text-muted">{t("preview.people")}</p>;
    case "automations":
      return (
        <>
          <p className="m-0 text-xs text-muted">{t("preview.automationsIntro")}</p>
          <ul className="m-0 flex list-none flex-col gap-1 p-0">
            {p.automations.map((a, i) => (
              <li key={i} className="flex flex-wrap items-baseline gap-2 text-[13px]">
                <span className="font-medium">{a.name}</span>
                {a.rhythm && <span className="text-xs text-muted">{describeRhythm(a.rhythm, said)}</span>}
                {a.by_hand && <small className="text-[11px] text-muted">{t("preview.byHand")}</small>}
              </li>
            ))}
          </ul>
          {p.programs.length > 0 && (
            <Section title={t("preview.programs")} count={p.programs.length}>
              <p className="m-0 text-xs text-muted">{t("preview.programsIntro")}</p>
              <Programs programs={p.programs} />
            </Section>
          )}
        </>
      );
    case "tasks":
      return (
        <ul className="m-0 flex list-none flex-col gap-1 p-0">
          {p.projects.map((x, i) => (
            <li key={i} className="flex flex-wrap items-baseline gap-2 text-[13px]">
              <span className="font-medium">{x.name}</span>
              <small className="text-[11px] text-muted">{t("preview.tasks", { count: x.tasks })}</small>
            </li>
          ))}
        </ul>
      );
    case "vault":
      return <p className="m-0 text-xs text-muted">{t("preview.vault")}</p>;
    case "skills":
      return (
        <Paths
          rows={p.skills.map((s) => ({
            path: s.path,
            detail: s.error ? `${t("preview.skillError")}: ${s.error}` : (s.name ?? undefined),
          }))}
        />
      );
    case "files":
      return (
        <>
          <p className="m-0 text-xs text-muted">{t("preview.files")}</p>
          <div className="max-h-80 overflow-auto">
            <Paths rows={p.files.map((f) => ({ path: f.path, detail: size(f.bytes) }))} />
          </div>
          {p.files_total > p.files.length && (
            <small className="text-[11px] text-muted">
              {t("preview.filesMore", { count: p.files_total - p.files.length })}
            </small>
          )}
        </>
      );
    case "behind":
      return (
        <>
          {p.logins.length > 0 && (
            <Section title={t("preview.logins")} count={p.logins.length}>
              <p className="m-0 text-xs text-muted">{t("preview.loginsIntro")}</p>
              {reasons(p.logins)}
            </Section>
          )}
          {p.not_imported.length > 0 && (
            <Section title={t("preview.notImported")} count={p.not_imported.length}>
              <p className="m-0 text-xs text-muted">{t("preview.behindIntro")}</p>
              {reasons(p.not_imported)}
            </Section>
          )}
        </>
      );
  }
}

type Chosen = Record<string, AgentImportChoice>;

const allOf = (secrets: AgentImport["preview"]["secrets"], chosen: Chosen): Chosen =>
  Object.fromEntries(secrets.map((s) => [s.id, chosen[s.id] ?? { id: s.id, as_provider: false }]));

/** The keys and passwords found, to tick one by one or all at once. */
function KeysToTick({
  secrets,
  chosen,
  onChange,
}: {
  secrets: AgentImport["preview"]["secrets"];
  chosen: Chosen;
  onChange: (chosen: Chosen) => void;
}) {
  const t = useTranslations("agentImports");
  const kept = Object.keys(chosen).length;
  const set = (id: string, choice: AgentImportChoice | null) => {
    const { [id]: _, ...others } = chosen;
    onChange(choice ? { ...others, [id]: choice } : others);
  };
  return (
    <>
      <Checkbox
        checked={kept === secrets.length}
        indeterminate={kept > 0 && kept < secrets.length}
        onChange={(e) => onChange(e.currentTarget.checked ? allOf(secrets, chosen) : {})}
        label={<b className="text-[13px] font-medium">{t("preview.allSecrets")}</b>}
      />
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {secrets.map((s) => (
          <li key={s.id} className="flex flex-col gap-1 rounded-xl border border-line bg-surface px-3 py-2">
            <Checkbox
              checked={Boolean(chosen[s.id])}
              onChange={(e) => set(s.id, e.currentTarget.checked ? { id: s.id, as_provider: false } : null)}
              label={
                <span className="text-[13px]">
                  <b className="font-medium">{s.name}</b> <code className="text-[11px]">{s.masked}</code>
                </span>
              }
              description={`${t(`kinds.${s.kind}`)} · ${s.source}`}
            />
            {s.provider && chosen[s.id] && (
              <Switch
                className="ms-8"
                size="xs"
                checked={chosen[s.id]?.as_provider ?? false}
                onChange={(e) => set(s.id, { id: s.id, as_provider: e.currentTarget.checked })}
                label={
                  <span className="inline-flex items-center gap-1.5">
                    <ProviderMark kind={s.provider} size={14} />
                    {t("preview.asProvider", { provider: t(`providers.${s.provider}`) })}
                  </span>
                }
              />
            )}
            {s.channel && (
              <small className="ms-8 text-[11px] text-muted">
                {t("preview.channel", { channel: t(`channels.${s.channel}`) })}
              </small>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function PreviewCard({
  item,
  starting,
  onStart,
}: {
  item: AgentImport;
  starting: boolean;
  onStart: (wanted: Wanted) => void;
}) {
  const t = useTranslations("agentImports");
  const format = useFormatter();
  const sure = useSure();
  const cancel = useCancelAgentImport();
  const p = item.preview;
  const platform = t(`platforms.${item.platform}`);
  const [open, setOpen] = useState<ImportPlace | null>(null);
  // Everything comes unless they say otherwise: a key left out by mistake would be missed later.
  const [chosen, setChosen] = useState<Record<string, AgentImportChoice>>(() =>
    Object.fromEntries(p.secrets.map((s) => [s.id, { id: s.id, as_provider: false }])),
  );
  const kept = Object.keys(chosen).length;
  const keepAll = (on: boolean) => setChosen(on ? allOf(p.secrets, chosen) : {});
  const [skip, setSkip] = useState<AgentImportPart[]>([]);
  const [folder, setFolder] = useState<string | null>(null);
  const looks = useLooks();
  const [finish, setFinish] = useState(true);
  const [picks, setPicks] = useState<Picks>({});
  const proposals = looks.offered ? item.proposals : [];
  // What is ticked is part of the work Bragnan finishes: without that work, nothing is.
  const picked = (x: Proposal) => finish && isPicked(picks, x);
  const tick = (x: Proposal, on: boolean) => {
    setPicks((now) => (finish ? pick(now, x, on) : pickOnly(proposals, x)));
    if (on) setFinish(true);
  };
  const comes = (part: AgentImportPart) => !skip.includes(part);
  const conversationsTotal = p.digest.conversations.length;
  const [documents, setDocuments] = useState(true);
  const [files, setFiles] = useState(false);
  const [which, setWhich] = useState<"none" | "recent" | "all">(conversationsTotal > 0 ? "recent" : "none");
  const [recent, setRecent] = useState(Math.min(20, conversationsTotal));
  // Only what comes can be read.
  const read: AgentImportDigestChoice = {
    documents: documents && comes("memory"),
    files: files && comes("files"),
    conversations: !comes("conversations")
      ? 0
      : which === "all"
        ? conversationsTotal
        : which === "recent"
          ? recent
          : 0,
  };
  const estimate = costOf([
    read.documents ? p.digest.documents : null,
    read.files ? p.digest.files : null,
    ...p.digest.conversations.slice(0, read.conversations),
  ]);
  const price = priceOf(estimate, item.price);
  const cards = cardsOfPreview(p);
  const parts = IMPORT_PARTS.filter((part) => cards.some((c) => c.place === part));
  const nothing = kept === 0 && parts.every((part) => !comes(part));

  return (
    <Card id="agent-import-preview" title={t("preview.title", { platform })} intro={t("preview.intro")}>
      <LookedAt item={item} />
      {parts.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="m-0 min-w-0 flex-1 basis-56 text-xs text-muted">{t("preview.choose")}</p>
          {parts.length > 4 && (
            <Button
              size="compact-xs"
              variant="subtle"
              onClick={() => setSkip(skip.length > 0 ? [] : [...parts])}
            >
              {t(skip.length > 0 ? "preview.all" : "preview.none")}
            </Button>
          )}
        </div>
      )}
      <ImportCards
        cards={cards}
        open={open}
        onOpen={(place) => setOpen((now) => (now === place ? null : place))}
        chosen={(place) =>
          isPart(place)
            ? comes(place)
            : place === "vault"
              ? kept === p.secrets.length || (kept > 0 ? "some" : false)
              : null
        }
        onChoose={(place, on) => {
          if (place === "vault") keepAll(on);
          else if (isPart(place)) setSkip((s) => (on ? s.filter((x) => x !== place) : [...s, place]));
        }}
      />
      {open && (
        <div
          role="region"
          aria-label={t(`cards.names.${open}`)}
          className="flex flex-col gap-3 rounded-2xl border border-line bg-surface p-3"
        >
          <h4 className="m-0 text-[13px] font-semibold">{t(`cards.names.${open}`)}</h4>
          <Held item={item} place={open} />
        </div>
      )}
      <BetterBefore item={item} proposals={proposals} ticked={picked} onTick={tick} />
      {p.secrets.length > 0 && (
        <Section title={t("preview.secrets")} count={p.secrets.length}>
          <p className="m-0 text-xs text-muted">{t("preview.secretsIntro")}</p>
          <KeysToTick secrets={p.secrets} chosen={chosen} onChange={setChosen} />
        </Section>
      )}
      {parts.includes("files") && comes("files") && <FolderChoice value={folder} onChange={setFolder} />}
      <Section title={t("digest.choose")} count={estimate.pieces}>
        <p className="m-0 text-xs text-muted">{t("digest.chooseIntro")}</p>
        {comes("memory") && p.digest.documents.pieces > 0 && (
          <Checkbox
            checked={documents}
            onChange={(e) => setDocuments(e.currentTarget.checked)}
            label={t("digest.documents", { count: p.digest.documents.pieces })}
          />
        )}
        {comes("files") && p.digest.files.pieces > 0 && (
          <Checkbox
            checked={files}
            onChange={(e) => setFiles(e.currentTarget.checked)}
            label={t("digest.files", { count: p.digest.files.pieces })}
          />
        )}
        {comes("conversations") && conversationsTotal > 0 && (
          <div className="flex flex-wrap items-center gap-3">
            <span className="text-[13px]">{t("digest.conversations")}</span>
            <SegmentedControl
              size="xs"
              value={which}
              onChange={(v) => setWhich(v as typeof which)}
              data={[
                { value: "none", label: t("digest.none") },
                { value: "recent", label: t("digest.recent") },
                { value: "all", label: t("digest.all", { count: conversationsTotal }) },
              ]}
            />
            {which === "recent" && (
              <NumberInput
                size="xs"
                className="w-24"
                min={1}
                max={conversationsTotal}
                value={recent}
                onChange={(v) => setRecent(Math.max(1, Math.min(conversationsTotal, Number(v) || 1)))}
                aria-label={t("digest.recentCount")}
              />
            )}
          </div>
        )}
        <p className="m-0 text-xs" aria-live="polite">
          {estimate.pieces === 0
            ? t("digest.nothing")
            : t("digest.estimate", {
                tokens: format.number(estimate.tokens_in + estimate.tokens_out),
                cost:
                  item.price && price !== null
                    ? format.number(price, { style: "currency", currency: item.price.currency })
                    : "none",
              })}
        </p>
      </Section>
      {looks.offered && (
        <Checkbox
          checked={finish}
          onChange={(e) => setFinish(e.currentTarget.checked)}
          label={<b className="text-[13px] font-medium">{t("look.finish")}</b>}
          description={t("look.finishHint")}
        />
      )}
      <p className="m-0 text-xs text-muted">{t("preview.kept")}</p>
      <div className="flex flex-wrap gap-2">
        <DisabledReason reason={nothing ? t("preview.nothing") : null}>
          <Button
            loading={starting}
            disabled={nothing}
            onClick={() =>
              onStart({
                secrets: Object.values(chosen),
                digest: read,
                skip: skip.filter((part) => parts.includes(part)),
                folder,
                then: looks.offered && finish ? looks.words(item, "after") : null,
                proposals: finish ? pickedIds(proposals, picks) : [],
              })
            }
          >
            {t("preview.run")}
          </Button>
        </DisabledReason>
        <Button
          variant="default"
          loading={cancel.isPending}
          disabled={starting}
          data-reason-shown
          onClick={() => void sure("importing", {}, () => cancel.mutate(item.id))}
        >
          {t("preview.cancel")}
        </Button>
      </div>
    </Card>
  );
}

/** What is in Bragnan now, what is not and why, and the archive it came from. */
function ReportCard({
  item,
  onSteps,
  onAlso,
  onKeys,
  onRetry,
  retrying,
}: {
  item: AgentImport;
  onSteps: () => void;
  onAlso: (part: AgentImportPart) => void;
  onKeys: (secrets: AgentImportChoice[]) => void;
  onRetry: () => void;
  retrying: boolean;
}) {
  const t = useTranslations("agentImports");
  const format = useFormatter();
  const tc = useTranslations("common");
  const looks = useLooks();
  const [behind, setBehind] = useState(false);
  const r = item.report;
  const platform = t(`platforms.${item.platform}`);
  if (!r) return null;
  const actions = (
    <>
      {item.steps.length > 0 && <StepsButton onClick={onSteps} />}
      <UndoButton item={item} />
    </>
  );
  if (r.error)
    return (
      <Card id="agent-import-report" title={t("steps.titleFailed", { platform })} actions={actions}>
        <Alert color="red">{item.archive_bytes == null ? t("report.failed") : t("steps.failed")}</Alert>
        {item.archive_bytes != null && (
          <Button className="self-start" loading={retrying} onClick={onRetry}>
            {tc("retry")}
          </Button>
        )}
        <NotUndone item={item} />
        <KeptArchive item={item} />
      </Card>
    );
  const cards = cardsOfReport(item);
  const aside = Object.entries(r.aside).filter(([, count]) => count > 0) as [keyof typeof r.aside, number][];
  const skillErrors = r.skills.filter((s) => s.error);
  const notChosen = new Set(r.secrets.filter((s) => s.outcome === "not_chosen").map((s) => s.id));
  const leftKeys = item.preview.secrets.filter((s) => notChosen.has(s.id));
  return (
    <Card
      id="agent-import-report"
      title={t("report.title", { platform })}
      intro={t("report.intro")}
      actions={actions}
    >
      <NotUndone item={item} />
      <LookedAt item={item} />
      <BetterAfter item={item} offered={looks.offered} />
      {r.check && <Counted check={r.check} some={r.left_out.length > 0} />}
      <ImportCards
        done
        cards={cards}
        open={behind ? "behind" : null}
        onOpen={() => setBehind((now) => !now)}
      />
      {behind && (
        <div className="flex flex-col gap-3 rounded-2xl border border-line bg-surface p-3">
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
        </div>
      )}
      <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-[13px] empty:hidden">
        {r.automations > 0 && <li>{t("report.paused", { count: r.automations })}</li>}
        {r.automations_by_hand > 0 && <li>{t("report.byHand", { count: r.automations_by_hand })}</li>}
        {r.files_known > 0 && <li>{t("report.filesKnown", { count: r.files_known })}</li>}
        {r.documents_known + r.conversation_duplicates > 0 && (
          <li>{t("report.duplicates", { count: r.documents_known + r.conversation_duplicates })}</li>
        )}
        {aside.map(([why, count]) => (
          <li key={why}>{t(`report.aside.${why}`, { count })}</li>
        ))}
      </ul>
      {r.programs.length > 0 && (
        <Section title={t("preview.programs")} count={r.programs.length}>
          <p className="m-0 text-xs text-muted">{t("report.programs")}</p>
          <Programs programs={r.programs} />
        </Section>
      )}
      {r.left_out.length > 0 && (
        <Section title={t("report.left.title")} count={r.left_out.length}>
          <p className="m-0 text-xs text-muted">
            {t(item.archive_bytes == null ? "report.left.gone" : "report.left.hint")}
          </p>
          <ul className="m-0 flex list-none flex-col gap-1 p-0" data-testid="import-left-out">
            {r.left_out.map((l) => (
              <li key={l.part} className="flex items-center gap-2 text-[13px]">
                <span className="font-medium">{t(`cards.names.${l.part}`)}</span>
                <span className="tabular-nums text-muted">{format.number(l.count)}</span>
                {item.archive_bytes != null && (
                  <Button
                    size="compact-xs"
                    variant="light"
                    className="ms-auto"
                    loading={retrying}
                    onClick={() => onAlso(l.part)}
                  >
                    {t("report.left.run")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </Section>
      )}
      {skillErrors.length > 0 && (
        <Section title={t("report.skillErrors")} count={skillErrors.length}>
          <Paths rows={skillErrors.map((s) => ({ path: s.path, detail: s.error ?? undefined }))} />
        </Section>
      )}
      {r.secrets.length > 0 && (
        <Section title={t("preview.secrets")} count={r.secrets.length}>
          <Paths rows={r.secrets.map((s) => ({ path: s.name, detail: t(`outcomes.${s.outcome}`) }))} />
          {leftKeys.length > 0 && item.archive_bytes != null && (
            <LeftKeys secrets={leftKeys} saving={retrying} onKeep={onKeys} />
          )}
        </Section>
      )}
      <KeptArchive item={item} />
    </Card>
  );
}

/** The keys and passwords nobody ticked, such as after an import the assistant did (ADR-0181). */
function LeftKeys({
  secrets,
  saving,
  onKeep,
}: {
  secrets: AgentImport["preview"]["secrets"];
  saving: boolean;
  onKeep: (secrets: AgentImportChoice[]) => void;
}) {
  const t = useTranslations("agentImports");
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<Chosen>({});
  const kept = Object.values(chosen);
  if (!open)
    return (
      <Button
        size="xs"
        variant="light"
        className="self-start"
        leftSection={<IconKey size={14} />}
        onClick={() => setOpen(true)}
      >
        {t("report.keys.choose")}
      </Button>
    );
  return (
    <>
      <p className="m-0 text-xs text-muted">{t("preview.secretsIntro")}</p>
      <KeysToTick secrets={secrets} chosen={chosen} onChange={setChosen} />
      <DisabledReason reason={kept.length === 0 ? t("report.keys.none") : null}>
        <Button
          size="xs"
          className="self-start"
          disabled={kept.length === 0}
          loading={saving}
          onClick={() => onKeep(kept)}
        >
          {t("report.keys.keep")}
        </Button>
      </DisabledReason>
    </>
  );
}

/** The archive as it came, kept until its owner deletes it. */
function KeptArchive({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports.archive");
  const tc = useTranslations("common");
  const size = useFileSize();
  const notify = useNotify();
  const forget = useDeleteAgentImportArchive();
  if (item.archive_bytes == null) return null;
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <IconArchive size={18} className="shrink-0 text-accent" aria-hidden="true" />
      <div className="min-w-48 flex-1">
        <b className="block text-[13px] font-medium">{t("title", { size: size(item.archive_bytes) })}</b>
        <small className="block text-[11px] text-muted">{t("hint")}</small>
      </div>
      <Button
        size="xs"
        variant="default"
        component="a"
        href={`/api/v1/imports/${item.id}/archive`}
        download
        leftSection={<IconDownload size={14} />}
      >
        {t("download")}
      </Button>
      <Button
        size="xs"
        variant="subtle"
        color="red"
        loading={forget.isPending}
        leftSection={<IconTrash size={14} />}
        onClick={async () => {
          if (await confirmAction({ message: t("confirm"), confirmLabel: tc("delete") }))
            forget.mutate(item.id, { onError: notify.error });
        }}
      >
        {tc("delete")}
      </Button>
    </div>
  );
}

/** Why a piece was not read, as the server says it; anything else is a failure. */
const REASONS = new Set(["deleted", "not_indexed", "unreadable", "partly_read", "not_read", "skipped"]);

const DIGEST_COLOR: Record<string, string> = {
  running: "yellow",
  paused: "orange",
  done: "green",
  cancelled: "gray",
};

/** What Bragnan reads of the import and what it learned (ADR-0056). */
function DigestCard({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports.digest");
  const format = useFormatter();
  const notify = useNotify();
  const control = useAgentImportDigest();
  const d = item.digest;
  const r = d.report;
  const finished = d.done + d.failed + d.skipped;
  const act = (action: "pause" | "resume" | "cancel") =>
    control.mutate({ id: item.id, action }, { onError: notify.error });
  return (
    <Card id="agent-import-digest" title={t("title")} intro={t("intro")}>
      <div className="flex flex-wrap items-center gap-3">
        <IconBrain size={18} className="text-accent" aria-hidden="true" />
        <InfoBadge
          info={t(`statusInfo.${d.status}`)}
          color={DIGEST_COLOR[d.status] ?? "gray"}
          variant="light"
        >
          {t(`status.${d.status}`)}
        </InfoBadge>
        <div className="flex min-w-40 flex-1 flex-col gap-1">
          <Progress
            value={d.total > 0 ? (finished / d.total) * 100 : 0}
            size="sm"
            aria-label={t("progress")}
          />
          <small className="text-[11px] text-muted">
            {t("count", { done: finished, total: d.total })}
            {d.current && d.status === "running" ? ` · ${t("current", { title: d.current })}` : ""}
          </small>
        </div>
        {d.status === "running" && (
          <Button size="xs" variant="default" loading={control.isPending} onClick={() => act("pause")}>
            {t("pause")}
          </Button>
        )}
        {d.status === "paused" && (
          <Button size="xs" loading={control.isPending} onClick={() => act("resume")}>
            {t("resume")}
          </Button>
        )}
        {(d.status === "running" || d.status === "paused") && (
          <Button
            size="xs"
            variant="subtle"
            color="red"
            loading={control.isPending}
            onClick={() => act("cancel")}
          >
            {t("stop")}
          </Button>
        )}
      </div>
      {d.status === "paused" && d.reason && <Alert color="yellow">{t(`reasons.${d.reason}`)}</Alert>}
      {r && (
        <>
          <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-[13px]">
            <li>{t("learned", { count: r.memories })}</li>
            {r.updated > 0 && <li>{t("updated", { count: r.updated })}</li>}
            {r.conflicts > 0 && <li>{t("conflicts", { count: r.conflicts })}</li>}
            <li>{t("people", { count: r.people, entities: r.entities })}</li>
            {r.relations > 0 && <li>{t("relations", { count: r.relations })}</li>}
            <li>
              {t("usage", {
                tokens: format.number(r.tokens_in + r.tokens_out),
                runs: r.runs,
                cost:
                  r.cost_micros != null && r.currency
                    ? format.number(r.cost_micros / 1e6, { style: "currency", currency: r.currency })
                    : "none",
              })}
            </li>
          </ul>
          {r.contexts.length > 0 && (
            <Section title={t("contexts")} count={r.contexts.length}>
              <Paths
                rows={r.contexts.map((c) => ({
                  path: c.title,
                  detail: c.created ? t("newContext") : undefined,
                }))}
              />
            </Section>
          )}
          {r.learned.length > 0 && (
            <details>
              <summary className="cursor-pointer text-xs text-muted">
                {t("showLearned", { count: r.learned.length })}
              </summary>
              <ul className="m-0 mt-2 flex list-none flex-col gap-1 p-0">
                {r.learned.map((l) => (
                  <li key={l.id} className="flex flex-wrap items-baseline gap-2 text-[13px]">
                    <span>{l.content}</span>
                    <InfoBadge
                      info={t(`outcomesInfo.${l.outcome}`)}
                      size="xs"
                      variant="light"
                      color={l.outcome === "conflict" ? "orange" : "gray"}
                    >
                      {t(`outcomes.${l.outcome}`)}
                    </InfoBadge>
                  </li>
                ))}
              </ul>
            </details>
          )}
          {r.not_read.length > 0 && (
            <Section title={t("notRead")} count={r.not_read.length}>
              <Paths
                rows={r.not_read.map((n) => ({
                  path: n.path,
                  detail: t(`notReadReasons.${REASONS.has(n.reason) ? n.reason : "failed"}`),
                }))}
              />
            </Section>
          )}
        </>
      )}
    </Card>
  );
}
