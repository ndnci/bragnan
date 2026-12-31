"use client";

import { Anchor, Button, Loader, PasswordInput, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconExternalLink,
  IconMail,
  IconPlus,
  IconRefresh,
  IconStar,
  IconTrash,
  IconWorldShare,
  IconWorldWww,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { CopyIcon } from "../Copy";
import { confirmAction } from "@/components/Confirm";
import { DisabledReason, Explained, GuideLink, InfoBadge, SubmitButton } from "@/components/Explain";
import { Notice } from "@/components/Notice";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  useAddInstanceDomain,
  useCheckInstanceDomain,
  useDomainForMail,
  useDomainForPages,
  useInstanceDomains,
  useMakeDomainMain,
  useRemoveInstanceDomain,
  useServeDomainOnPlatform,
  useServer,
  type DomainRecord,
  type DomainRecordCheck,
  type InstanceDomain,
  type InstanceDomains,
  type ServerJob,
} from "@/lib/api";
import { useOffered } from "@/lib/access";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { FormerMainCard, WhatChanges } from "./domains/Moves";
import { JobProgress } from "./server/ServerJob";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

const statusColor: Record<InstanceDomain["status"], string> = {
  pending: "yellow",
  verified: "green",
  failing: "red",
};

/** Administration → Domains (ADR-0075): the domains that open this Bragnan. */
export function DomainsSettings() {
  const t = useTranslations("domains");
  const tc = useTranslations();
  const view = useInstanceDomains();
  const [adding, setAdding] = useState(false);
  const [records, setRecords] = useState<string | null>(null);
  const [main, setMain] = useState<InstanceDomain | null>(null);

  if (view.isPending) return <PanelSkeleton />;
  if (view.isError) return <Alert color="red">{errorMessage(view.error, tc)}</Alert>;
  const v = view.data;
  const shown = v.domains.find((d) => d.id === records) ?? null;

  if (v.serving === "cloud")
    return (
      <div className="flex flex-col gap-4">
        <MainCard v={v} />
        <Card id="domains-cloud" title={t("others")} intro={t("cloud")}>
          {v.cloud_url && (
            <Anchor
              href={v.cloud_url}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1"
            >
              {t("openCloud")} <IconExternalLink size={14} aria-hidden="true" />
            </Anchor>
          )}
        </Card>
      </div>
    );

  return (
    <div className="flex flex-col gap-4">
      <MainCard v={v} />
      <FormerMainCard v={v} />
      <Card
        id="domains-others"
        title={t("others")}
        intro={t("othersIntro")}
        actions={
          // Tailscale serves the address it gave, and no other.
          byTailscale(v) ? undefined : (
            <Button size="xs" leftSection={<IconPlus size={14} />} onClick={() => setAdding(true)}>
              {t("add")}
            </Button>
          )
        }
      >
        {v.domains.length === 0 ? (
          <Empty>{t("none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("list")}>
            {v.domains.map((d) => (
              <DomainRow
                key={d.id}
                v={v}
                d={d}
                onRecords={() => setRecords(d.id)}
                onMain={() => setMain(d)}
              />
            ))}
          </ul>
        )}
        <Serving v={v} />
      </Card>
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")} size="lg">
        <AddFlow v={v} onDone={() => setAdding(false)} />
      </FormModal>
      <FormModal
        opened={shown !== null}
        onClose={() => setRecords(null)}
        title={shown?.domain ?? ""}
        size="lg"
      >
        {shown && <RecordsStep v={v} domain={shown} onDone={() => setRecords(null)} />}
      </FormModal>
      <FormModal
        opened={main !== null}
        onClose={() => setMain(null)}
        title={main ? t("main.title", { domain: main.domain }) : ""}
        guarded
      >
        {main && <MakeMain v={v} domain={main} onDone={() => setMain(null)} />}
      </FormModal>
    </div>
  );
}

function MainCard({ v }: { v: InstanceDomains }) {
  const t = useTranslations("domains");
  return (
    <Card
      id="domains-main"
      title={t("mainTitle")}
      intro={t("mainIntro")}
      actions={
        <InfoBadge size="sm" variant="light" color="accent" info={t("mainInfo")}>
          {t("mainBadge")}
        </InfoBadge>
      }
    >
      <p className="m-0 flex items-center gap-2 font-mono text-sm" data-testid="main-domain">
        <IconWorldWww size={16} aria-hidden="true" />
        {v.main}
      </p>
      {v.way_in && (
        <p className="m-0 text-sm text-muted" data-testid="way-in">
          {t(`wayIn.${v.way_in}`)}
        </p>
      )}
      {!v.way_in && opensHereOnly(v.main) && (
        <Alert color="blue" title={t("wayIn.localTitle")}>
          <div className="flex flex-col gap-3">
            <p className="m-0">{t("wayIn.local")}</p>
            <GuideLink page="docs/operations/way-in" />
          </div>
        </Alert>
      )}
    </Card>
  );
}

const byTailscale = (v: InstanceDomains) => v.way_in === "tailscale" || v.way_in === "tailscale_public";

/** An address of the machine itself: nothing else can open it. */
const opensHereOnly = (host: string) =>
  /^(localhost|127(\.\d+){3}|\[?::1\]?)$/.test(host.replace(/:\d+$/, "")) || host === "::1";

/** How the extra domains are served here, in one line. */
function Serving({ v }: { v: InstanceDomains }) {
  const t = useTranslations("domains.serving");
  const text = byTailscale(v)
    ? t("tailscale")
    : v.way_in === "cloudflare"
      ? t("cloudflare")
      : v.serving === "caddy"
        ? t("caddy")
        : v.serving === "platform"
          ? t("platform", { platform: platformName(v.platform) })
          : v.platform
            ? t("platformManual", { platform: platformName(v.platform) })
            : t("manual");
  return <p className="m-0 text-xs text-muted">{text}</p>;
}

function platformName(p: string | null | undefined) {
  return p === "coolify" ? "Coolify" : p === "dokploy" ? "Dokploy" : p === "openship" ? "OpenShip" : "";
}

function DomainRow({
  v,
  d,
  onRecords,
  onMain,
}: {
  v: InstanceDomains;
  d: InstanceDomain;
  onRecords: () => void;
  onMain: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("domains");
  const notify = useNotify();
  const ago = useRelativeTime();
  const openSettings = useUi((s) => s.openSettings);
  const check = useCheckInstanceDomain();
  const mail = useDomainForMail();
  const pages = useDomainForPages();
  const pagesOffered = useOffered("public_pages");
  const sure = useSure();
  const serve = useServeDomainOnPlatform();
  const remove = useRemoveInstanceDomain();
  const verified = d.status === "verified";
  const keepForPages = (on: boolean) => pages.mutate({ id: d.id, on }, { onError: notify.error });
  const mailDomainElsewhere = Boolean(v.mail_domain && v.mail_domain !== d.domain);

  return (
    <li
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      data-testid={`domain-${d.domain}`}
    >
      <div className="flex flex-wrap items-center gap-2">
        <b className="min-w-0 font-mono text-sm break-all">{d.domain}</b>
        <InfoBadge size="sm" variant="light" color={statusColor[d.status]} info={t(`status.${d.status}Info`)}>
          {t(`status.${d.status}`)}
        </InfoBadge>
        {d.use_for_mail && (
          <InfoBadge size="sm" variant="light" color="gray" info={t("forMailInfo")}>
            {t("forMail")}
          </InfoBadge>
        )}
        {d.for_pages && (
          <InfoBadge
            size="sm"
            variant="light"
            color={d.has_page ? "orange" : "gray"}
            info={t(d.has_page ? "forPages.there" : "forPages.free")}
          >
            {t("forPages.badge")}
          </InfoBadge>
        )}
        {d.on_platform && (
          <InfoBadge size="sm" variant="light" color="gray" info={t("onPlatformInfo")}>
            {t("onPlatform", { platform: platformName(v.platform) })}
          </InfoBadge>
        )}
      </div>
      {d.last_error && d.status !== "verified" && <Notice>{t(`problem.${problemKey(d.last_error)}`)}</Notice>}
      {d.checked_at && <p className="m-0 text-xs text-muted">{t("checked", { when: ago(d.checked_at) })}</p>}
      <div className="flex flex-wrap gap-2">
        <Explained info={tips("domain.records")}>
          <Button size="xs" variant="default" onClick={onRecords}>
            {t("showRecords")}
          </Button>
        </Explained>
        <Explained info={tips("domain.check")}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconRefresh size={14} />}
            loading={check.isPending}
            onClick={() => check.mutate(d.id, { onError: notify.error })}
          >
            {t("checkNow")}
          </Button>
        </Explained>
        {verified && v.serving === "platform" && !d.on_platform && (
          <Explained info={tips("domain.platform")}>
            <Button
              size="xs"
              variant="default"
              loading={serve.isPending}
              onClick={async () => {
                const ok = await confirmAction({
                  title: t("platform.title", { platform: platformName(v.platform) }),
                  message: t("platform.message", { domain: d.domain, platform: platformName(v.platform) }),
                  confirmLabel: t("platform.confirm"),
                  danger: false,
                });
                if (ok)
                  serve.mutate(d.id, {
                    onError: notify.error,
                    onSuccess: () => notify.saved(t("platform.done")),
                  });
              }}
            >
              {t("platform.button", { platform: platformName(v.platform) })}
            </Button>
          </Explained>
        )}
        {verified && v.mail_available && !d.use_for_mail && !mailDomainElsewhere && (
          <Explained info={tips("domain.mail")}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconMail size={14} />}
              loading={mail.isPending}
              onClick={() =>
                mail.mutate(d.id, {
                  onError: notify.error,
                  onSuccess: () => openSettings("addressDomain"),
                })
              }
            >
              {t("useForMail")}
            </Button>
          </Explained>
        )}
        {(verified || d.for_pages) && !byTailscale(v) && (
          <DisabledReason
            reason={d.for_pages || pagesOffered ? null : t("forPages.off")}
            info={tips(d.for_pages ? "domain.pagesStop" : "domain.pages")}
          >
            <Button
              size="xs"
              variant="default"
              leftSection={<IconWorldShare size={14} />}
              disabled={!d.for_pages && !pagesOffered}
              loading={pages.isPending}
              onClick={() =>
                d.has_page
                  ? void sure("domainPages", { name: d.domain }, () => keepForPages(false))
                  : keepForPages(!d.for_pages)
              }
            >
              {t(d.for_pages ? "forPages.stop" : "forPages.keep")}
            </Button>
          </DisabledReason>
        )}
        {verified && !d.for_pages && !byTailscale(v) && (
          <Explained info={tips("domain.main")}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconStar size={14} />}
              onClick={async () => {
                // Where Bragnan cannot do it by itself, the steps are shown instead: nothing to confirm.
                if (!v.can_make_main) return onMain();
                const ok = await confirmAction({
                  title: t("main.confirmTitle", { domain: d.domain }),
                  message: <Consequences v={v} domain={d.domain} />,
                  confirmLabel: t("main.confirm"),
                });
                if (ok) onMain();
              }}
            >
              {t("makeMain")}
            </Button>
          </Explained>
        )}
        <Button
          size="xs"
          variant="subtle"
          color="red"
          leftSection={<IconTrash size={14} />}
          loading={remove.isPending}
          onClick={async () => {
            const ok = await confirmAction({
              title: t("remove.title"),
              message: (
                <div className="flex flex-col gap-2">
                  <p className="m-0">{t("remove.message", { domain: d.domain })}</p>
                  {d.use_for_mail && <p className="m-0">{t("remove.mail")}</p>}
                  {d.on_platform && (
                    <p className="m-0">{t("remove.platform", { platform: platformName(v.platform) })}</p>
                  )}
                </div>
              ),
              confirmLabel: t("remove.confirm"),
            });
            if (ok)
              remove.mutate(d.id, { onError: notify.error, onSuccess: () => notify.saved(t("remove.done")) });
          }}
        >
          {t("remove.button")}
        </Button>
      </div>
    </li>
  );
}

const problems = ["missing", "wrong_value", "lookup_failed", "main_unresolved"];
function problemKey(code: string) {
  return problems.includes(code) ? code : "other";
}

/** Add a domain: its name, then the records to create, then the check. */
function AddFlow({ v, onDone }: { v: InstanceDomains; onDone: () => void }) {
  const t = useTranslations("domains");
  const tc = useTranslations();
  const add = useAddInstanceDomain();
  const [name, setName] = useState("");
  const errs = fieldErrors(add.error, tc);
  const added = add.data ? (v.domains.find((d) => d.id === add.data.id) ?? add.data) : null;

  if (added) return <RecordsStep v={v} domain={added} onDone={onDone} />;
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(name.trim());
      }}
    >
      <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-sm">
        <li>{t("steps.name")}</li>
        <li>{t("steps.records")}</li>
        <li>{t("steps.check")}</li>
      </ol>
      <TextInput
        label={t("name")}
        description={t("nameHelp")}
        placeholder="mydomain.com"
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={errs.domain}
        autoComplete="off"
        data-autofocus
        required
      />
      {add.isError && !errs.domain && <Alert color="red">{errorMessage(add.error, tc)}</Alert>}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={add.isPending} disabled={!name.trim()}>
          {t("continue")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** The records of a domain, what each one is for, and the check. */
function RecordsStep({
  v,
  domain,
  onDone,
}: {
  v: InstanceDomains;
  domain: InstanceDomain;
  onDone: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("domains");
  const notify = useNotify();
  const check = useCheckInstanceDomain();
  const checks = check.data?.checks;
  const d = check.data?.domain ?? domain;
  const result = (r: DomainRecord) =>
    checks?.find((c) => c.type === r.type && c.name === r.name && c.purpose === r.purpose);
  const ownership = d.records.filter((r) => r.purpose === "ownership");
  const reach = d.records.filter((r) => r.purpose !== "ownership");

  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm">{t("recordsIntro", { domain: d.domain })}</p>
      <section className="flex flex-col gap-2" aria-labelledby="domain-step-ownership">
        <h4 id="domain-step-ownership" className="m-0 text-sm font-semibold">
          {t("ownershipTitle")}
        </h4>
        <p className="m-0 text-xs text-muted">{t("ownershipHelp")}</p>
        {ownership.map((r) => (
          <RecordCard key={`${r.type}-${r.name}`} record={r} check={result(r)} />
        ))}
      </section>
      <section className="flex flex-col gap-2" aria-labelledby="domain-step-reach">
        <h4 id="domain-step-reach" className="m-0 text-sm font-semibold">
          {t("reachTitle")}
        </h4>
        <p className="m-0 text-xs text-muted">
          {v.main_addresses.length ? t("reachHelp", { main: v.main }) : t("reachUnknown", { main: v.main })}
        </p>
        {reach.map((r) => (
          <RecordCard key={`${r.type}-${r.name}-${r.value}`} record={r} check={result(r)} />
        ))}
      </section>
      <p className="m-0 text-xs text-muted">{t("propagation")}</p>
      {d.status === "verified" ? (
        <Alert color="green" title={t("verifiedTitle")}>
          <NextSteps v={v} />
        </Alert>
      ) : (
        checks && (
          <Alert color="yellow" role="status">
            {t(`problem.${problemKey(d.last_error ?? "")}`)}
          </Alert>
        )
      )}
      <FormActions onCancel={onDone}>
        <Explained info={tips("domain.check")}>
          <Button
            leftSection={<IconRefresh size={14} />}
            loading={check.isPending}
            onClick={() => check.mutate(domain.id, { onError: notify.error })}
          >
            {t("checkNow")}
          </Button>
        </Explained>
      </FormActions>
    </div>
  );
}

/** What happens once a domain is verified, by kind of installation. */
function NextSteps({ v }: { v: InstanceDomains }) {
  const t = useTranslations("domains.next");
  const p = platformName(v.platform);
  if (v.serving === "caddy") return <>{t("caddy")}</>;
  if (v.serving === "platform") return <>{t("platform", { platform: p })}</>;
  return (
    <ol className="m-0 flex list-decimal flex-col gap-1 ps-5">
      <li>{p ? t("manualPlatform", { platform: p }) : t("manualProxy")}</li>
      <li>{t("manualCertificate")}</li>
      <li>{t("manualRedirect", { main: v.main })}</li>
    </ol>
  );
}

function RecordCard({ record: r, check }: { record: DomainRecord; check?: DomainRecordCheck }) {
  const t = useTranslations("domains");
  return (
    <div
      className="flex flex-col gap-1.5 rounded-xl border border-line bg-surface p-3"
      data-testid={`domain-record-${r.purpose}-${r.type}`}
    >
      <div className="flex flex-wrap items-center gap-2">
        <b className="text-sm">{t(`purpose.${r.purpose}`)}</b>
        {!r.required && (
          <InfoBadge size="sm" variant="light" color="gray" info={t("aliasInfo")}>
            {t("alternative")}
          </InfoBadge>
        )}
        {check && (
          <InfoBadge
            size="sm"
            variant="light"
            color={check.found ? "green" : r.required ? "red" : "gray"}
            info={check.found ? t("foundInfo") : t(`problem.${problemKey(check.problem ?? "")}`)}
          >
            {check.found ? t("found") : t(`problemShort.${problemKey(check.problem ?? "")}`)}
          </InfoBadge>
        )}
      </div>
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
        <dt className="text-muted">{t("type")}</dt>
        <dd className="m-0 font-mono">{r.type}</dd>
        <dt className="text-muted">{t("recordName")}</dt>
        <dd className="m-0 flex min-w-0 items-center gap-1">
          <span className="font-mono break-all">{r.name}</span>
          <CopyIcon value={r.name} />
        </dd>
        <dt className="text-muted">{t("value")}</dt>
        <dd className="m-0 flex min-w-0 items-center gap-1">
          {r.value ? (
            <>
              <span className="font-mono break-all">{r.value}</span>
              <CopyIcon value={r.value} />
            </>
          ) : (
            <span className="text-muted">{t("serverAddress")}</span>
          )}
        </dd>
        {check && !check.found && check.observed.length > 0 && (
          <>
            <dt className="text-muted">{t("observed")}</dt>
            <dd className="m-0 font-mono break-all">{check.observed.join(", ")}</dd>
          </>
        )}
      </dl>
      <p className="m-0 text-xs text-muted">{t(`explain.${r.purpose}`)}</p>
    </div>
  );
}

/** What changes with the main domain, said before anything is done. */
function Consequences({ v, domain }: { v: InstanceDomains; domain: string }) {
  const t = useTranslations("domains.main");
  return (
    <div className="flex flex-col gap-3 text-sm">
      <p className="m-0">{t("intro", { domain, main: v.main })}</p>
      <p className="m-0">{t("former", { main: v.main })}</p>
      {v.needs_password && !v.has_password && <Notice>{t("signInAgain")}</Notice>}
      {v.to_change.length > 0 && <WhatChanges list={v.to_change} domain={domain} />}
    </div>
  );
}

/**
 * Makes a domain the main one, once the consequences were confirmed: the password when the sign-in
 * is not recent, then the change and how it goes. Where Bragnan cannot do it, the steps to follow.
 */
function MakeMain({ v, domain, onDone }: { v: InstanceDomains; domain: InstanceDomain; onDone: () => void }) {
  const t = useTranslations("domains.main");
  const tc = useTranslations();
  const make = useMakeDomainMain();
  const server = useServer();
  const [password, setPassword] = useState("");
  const [job, setJob] = useState<ServerJob | null>(null);
  const [platformDone, setPlatformDone] = useState(false);
  const asks = v.needs_password && v.has_password;
  const errs = fieldErrors(make.error, tc);
  const started = useRef(false);
  const start = (pw: string | null) =>
    make.mutate(
      { id: domain.id, password: pw },
      {
        onSuccess: (change) => {
          if (change.job) setJob(change.job);
          else setPlatformDone(true);
        },
      },
    );
  const now = v.can_make_main && !asks && !(v.needs_password && !v.has_password);
  useEffect(() => {
    // Confirmed already, and nothing to ask: the change starts as the window opens.
    if (now && !started.current) {
      started.current = true;
      start(null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [now]);

  if (job) {
    const live = server.data?.status?.job?.id === job.id ? server.data.status.job : job;
    return <JobProgress job={live} onClose={onDone} />;
  }
  if (platformDone)
    return (
      <Finished onDone={onDone}>
        {t("platformStarted", { platform: platformName(v.platform), domain: domain.domain })}
      </Finished>
    );
  if (!v.can_make_main)
    return (
      <div className="flex flex-col gap-4">
        <Consequences v={v} domain={domain.domain} />
        <p className="m-0 text-sm font-semibold">{t("manualTitle")}</p>
        <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-sm">
          <li>
            {v.platform ? t("manualPlatform", { platform: platformName(v.platform) }) : t("manualEnv")}
            <code className="mt-1 block font-mono text-xs break-all">
              BRAGNAN_PUBLIC_URL=https://{domain.domain}
            </code>
          </li>
          <li>{t("manualProxy", { domain: domain.domain })}</li>
          <li>{t("manualRestart")}</li>
        </ol>
        <FormActions onCancel={onDone}>{null}</FormActions>
      </div>
    );
  if (v.needs_password && !v.has_password)
    return (
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm">{t("signInAgain")}</p>
        <FormActions onCancel={onDone}>{null}</FormActions>
      </div>
    );
  if (!asks)
    return make.isError ? (
      <div className="flex flex-col gap-4">
        <Alert color="red">{Object.values(errs)[0] ?? errorMessage(make.error, tc)}</Alert>
        <FormActions onCancel={onDone}>{null}</FormActions>
      </div>
    ) : (
      <p className="m-0 flex items-center gap-2 text-sm" role="status">
        <Loader size={16} />
        {t("starting")}
      </p>
    );
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        start(password);
      }}
    >
      <PasswordInput
        label={t("password")}
        description={t("passwordWhy")}
        autoComplete="current-password"
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password}
        data-autofocus
        required
      />
      {make.isError && !errs.password && (
        <Alert color="red">{Object.values(errs)[0] ?? errorMessage(make.error, tc)}</Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={make.isPending} disabled={!password}>
          {t("start")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Finished({ onDone, children }: { onDone: () => void; children: ReactNode }) {
  const tc = useTranslations("common");
  return (
    <div className="flex flex-col gap-4" role="status">
      <p className="m-0 text-sm">{children}</p>
      <div className="flex justify-end">
        <Button onClick={onDone}>{tc("close")}</Button>
      </div>
    </div>
  );
}
