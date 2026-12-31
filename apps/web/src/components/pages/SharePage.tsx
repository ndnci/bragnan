"use client";

import { ActionIcon, Anchor, Button, PasswordInput, SegmentedControl, Switch, Tooltip } from "@mantine/core";
import {
  IconExternalLink,
  IconEye,
  IconPencil,
  IconPhoto,
  IconRoute,
  IconShare2,
  IconUserMinus,
  IconWorldOff,
  IconWorldWww,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { createElement, useState } from "react";
import type { Schemas } from "@bragnan/sdk";
import { forVisitors } from "@bragnan/client/pages";
import { opens, useCan, useOffered } from "@/lib/access";
import { useMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import {
  usePageDomains,
  usePageShares,
  usePublicPages,
  usePutPublicPage,
  useRemovePublicPage,
  useSharePage,
  useStopSharingPage,
  type Page,
  type PageShare,
  type PublicPage,
} from "@/lib/pages";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { Alert } from "../Alert";
import { Avatar } from "../Avatar";
import { CopyLine } from "../CopyLine";
import { DateField } from "../DateField";
import { DisabledReason, Explained, InfoBadge, SubmitButton } from "../Explain";
import { FormModal } from "../FormModal";
import { Card, ListSkeleton, useNotify } from "../panels/ui";
import { QrCode } from "../QrCode";
import { Select } from "../Select";
import { WorkspaceIcon } from "../WorkspaceIcon";
import { iconOf, useTileName } from "./meta";

/** The page has no domain of its own. */
const ORDINARY = "ordinary";

/** Whether the person may put a page on the web, or has one there to take off. */
function useWeb(there: boolean) {
  const offered = useOffered("public_pages");
  const allowed = useCan("share_links");
  return (offered && allowed) || there;
}

/** Opens what decides who sees a page. */
export function ShareButton({ page }: { page: Page }) {
  const t = useTranslations("pages.share");
  const tips = useTranslations("tips.pages");
  const [open, setOpen] = useState(false);
  return (
    <>
      <Explained info={tips("share")}>
        <Button
          variant="default"
          className="page-bar-button"
          leftSection={<IconShare2 size={16} aria-hidden="true" />}
          onClick={() => setOpen(true)}
        >
          <span className="page-bar-word">{t("open")}</span>
        </Button>
      </Explained>
      {open && <SharePage page={page} onClose={() => setOpen(false)} />}
    </>
  );
}

/** Whose page it is, or who else sees it: nothing for one that only the person sees. */
export function ShownBy({ page }: { page: Page }) {
  const t = useTranslations("pages.share");
  if (page.owner != null)
    return (
      <p className="m-0 truncate text-xs text-muted" dir="auto">
        {t(page.access === "see" ? "seeing" : "changing", { name: page.owner })}
      </p>
    );
  if (!page.shared && !page.on_the_web) return null;
  return (
    <p className="m-0 mt-0.5 flex flex-wrap gap-1.5">
      <PageBadges page={page} />
    </p>
  );
}

export function PageBadges({ page }: { page: Page }) {
  const t = useTranslations("pages.share");
  return (
    <>
      {page.shared && (
        <InfoBadge size="sm" variant="light" color="accent" tt="none" info={t("sharedAbout")}>
          {t("shared")}
        </InfoBadge>
      )}
      {page.on_the_web && (
        <InfoBadge size="sm" variant="light" color="orange" tt="none" info={t("webAbout")}>
          {t("web")}
        </InfoBadge>
      )}
    </>
  );
}

/** Who sees a page: people and spaces of this Bragnan, and anyone on the web (ADR-0270). */
export function SharePage({ page, onClose }: { page: Page; onClose: () => void }) {
  const t = useTranslations("pages.share");
  return (
    <FormModal opened onClose={onClose} title={t("title", { name: page.name })} size="lg">
      <Sharing page={page} onClose={onClose} />
    </FormModal>
  );
}

/** What that window holds, in the settings of a page too. */
export function Sharing({ page, onClose }: { page: Page; onClose: () => void }) {
  const t = useTranslations("pages.share");
  const web = useWeb(page.on_the_web);
  const [where, setWhere] = useState<"people" | "web">("people");
  return (
    <div className="flex flex-col gap-5">
      {web && (
        <SegmentedControl
          fullWidth
          aria-label={t("where")}
          value={where}
          onChange={(v) => setWhere(v === "web" ? "web" : "people")}
          data={[
            { value: "people", label: t("people") },
            { value: "web", label: t("web") },
          ]}
        />
      )}
      {web && where === "web" ? <OnTheWeb page={page} /> : <People page={page} onClose={onClose} />}
    </div>
  );
}

const RIGHTS = { see: IconEye, change: IconPencil } as const;
type Right = keyof typeof RIGHTS;

function useRights() {
  const t = useTranslations("pages.share");
  return (Object.keys(RIGHTS) as Right[]).map((value) => ({
    value,
    label: t(`rights.${value}.name`),
    hint: t(`rights.${value}.about`),
    icon: createElement(RIGHTS[value], { size: 15, "aria-hidden": true }),
  }));
}

/** A person, or a space with its own mark. */
function Mark({ who }: { who: Pick<PageShare, "name" | "workspace_id"> }) {
  const space = useMe().data?.workspaces.find((w) => w.id === who.workspace_id);
  return space ? <WorkspaceIcon workspace={space} size={26} /> : <Avatar name={who.name} size={26} />;
}

function People({ page, onClose }: { page: Page; onClose: () => void }) {
  const tips = useTranslations("tips.pages");
  const t = useTranslations("pages.share");
  const tc = useTranslations();
  const notify = useNotify();
  const sure = useSure();
  const openSettings = useUi((s) => s.openSettings);
  const rights = useRights();
  const found = usePageShares(page.id);
  const share = useSharePage(page.id);
  const stop = useStopSharingPage(page.id);
  const [who, setWho] = useState<string | null>(null);
  const [right, setRight] = useState<Right>("see");
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <ListSkeleton rows={2} />;
  const { shares, candidates } = found.data;
  const option = (c: (typeof candidates)[number]) => ({
    value: (c.workspace_id ?? c.user_id)!,
    label: c.name,
    icon: <Mark who={c} />,
    ...(c.workspace_id && { hint: t("whole") }),
  });
  const spaces = candidates.filter((c) => c.workspace_id);
  const persons = candidates.filter((c) => c.user_id);
  const chosen = candidates.find((c) => (c.workspace_id ?? c.user_id) === who);
  return (
    <div className="flex flex-col gap-5">
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      {candidates.length > 0 ? (
        <form
          className="flex flex-wrap items-end gap-2"
          aria-label={t("people")}
          onSubmit={(e) => {
            e.preventDefault();
            if (!chosen) return;
            share.mutate(
              {
                user_id: chosen.user_id,
                workspace_id: chosen.workspace_id,
                can_change: right === "change",
              },
              { onSuccess: () => setWho(null), onError: notify.error },
            );
          }}
        >
          <Select
            className="min-w-0 flex-[2_1_200px]"
            label={t("with")}
            placeholder={t("withWho")}
            value={chosen ? who : null}
            onChange={setWho}
            data={[
              ...(spaces.length ? [{ group: t("spaces"), items: spaces.map(option) }] : []),
              ...(persons.length ? [{ group: t("persons"), items: persons.map(option) }] : []),
            ]}
          />
          <Select
            className="min-w-0 flex-[1_1_150px]"
            label={t("right")}
            allowDeselect={false}
            value={right}
            onChange={(v) => setRight(v === "change" ? "change" : "see")}
            data={rights}
          />
          <SubmitButton disabled={!chosen} reason={t("needsWho")} loading={share.isPending}>
            {t("open")}
          </SubmitButton>
        </form>
      ) : (
        shares.length === 0 && (
          <Alert color="blue" variant="light" title={t("alone")}>
            <div className="flex flex-col items-start gap-2">
              {t("aloneBody")}
              <Explained info={tips("invite")}>
                <Button
                  size="compact-sm"
                  variant="default"
                  onClick={() => {
                    onClose();
                    openSettings("people");
                  }}
                >
                  {t("invite")}
                </Button>
              </Explained>
            </div>
          </Alert>
        )
      )}
      {shares.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("shared")}>
          {shares.map((s) => (
            <li key={s.id} className="flex items-center gap-2.5 text-sm">
              <Mark who={s} />
              <span className="min-w-0 flex-1">
                <span className="block truncate" dir="auto">
                  {s.name}
                </span>
                {s.workspace_id && <span className="block text-xs text-muted">{t("whole")}</span>}
              </span>
              <Select
                size="xs"
                w={130}
                aria-label={t("rightOf", { name: s.name })}
                allowDeselect={false}
                value={s.can_change ? "change" : "see"}
                data={rights}
                onChange={(v) =>
                  share.mutate(
                    { user_id: s.user_id, workspace_id: s.workspace_id, can_change: v === "change" },
                    { onError: notify.error },
                  )
                }
              />
              <Tooltip label={t("stop", { name: s.name })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("stop", { name: s.name })}
                  loading={stop.isPending && stop.variables === s.id}
                  onClick={() =>
                    void sure("pageShare", { name: s.name }, () =>
                      stop.mutate(s.id, { onError: notify.error }),
                    )
                  }
                >
                  <IconUserMinus size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function OnTheWeb({ page }: { page: Page }) {
  const tc = useTranslations();
  const pages = usePublicPages();
  const domains = usePageDomains();
  if (pages.isError && !pages.data) return <Alert color="red">{errorMessage(pages.error, tc)}</Alert>;
  if (!pages.data || domains.isPending) return <ListSkeleton rows={3} />;
  const there = pages.data.find((p) => p.page_id === page.id);
  return (
    <WebSettings key={there?.updated_at ?? "new"} page={page} there={there} domains={domains.data ?? []} />
  );
}

function WebSettings({
  page,
  there,
  domains,
}: {
  page: Page;
  there: PublicPage | undefined;
  domains: Schemas["PageDomain"][];
}) {
  const tips = useTranslations("tips.pages");
  const t = useTranslations("pages.public");
  // What the page of an app on the web says too (ADR-0202).
  const ta = useTranslations("apps.public");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const tz = useTimeZone();
  const put = usePutPublicPage(page.id);
  const remove = useRemovePublicPage();
  const offered = useWeb(false);
  const lastDay = there?.expires_at ? zonedParts(there.expires_at, tz).date : "";
  const [follows, setFollows] = useState(there?.follows ?? false);
  const [locked, setLocked] = useState(there?.locked ?? false);
  const [password, setPassword] = useState("");
  const [listed, setListed] = useState(there?.listed ?? false);
  const [until, setUntil] = useState(lastDay);
  const [domain, setDomain] = useState(there?.domain_id ?? ORDINARY);
  const wrong = put.error ? fieldErrors(put.error, tc) : {};
  const same =
    !!there &&
    !there.outdated &&
    follows === there.follows &&
    locked === there.locked &&
    listed === there.listed &&
    until === lastDay &&
    domain === (there.domain_id ?? ORDINARY) &&
    !password;
  const { seen } = forVisitors(page.tiles);
  const why = !offered
    ? t("off")
    : seen.length === 0
      ? t("nothing")
      : same
        ? ta("same")
        : locked && !there?.locked && !password
          ? ta("needsPassword")
          : null;
  const medium = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium", timeZone: tz });
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        put.mutate(
          {
            follows,
            locked,
            listed: listed && !locked,
            password: locked && password ? password : null,
            // The whole of the last day.
            expires_at: until ? zonedToIso(until, "23:59", tz) : null,
            domain_id: domain === ORDINARY ? null : domain,
          },
          { onSuccess: () => notify.saved() },
        );
      }}
    >
      {there ? (
        <section className="flex flex-wrap items-start gap-4" aria-label={ta("address")}>
          <QrCode value={there.url} alt={ta("qr")} size={128} />
          <div className="flex min-w-0 flex-[1_1_260px] flex-col gap-2">
            <CopyLine text={there.url} label={ta("address")} />
            <span className="text-xs text-muted">
              {ta("facts", { since: medium(there.created_at), opened: there.opened })}
              {there.expires_at && ` · ${t("until", { day: medium(there.expires_at) })}`}
            </span>
            <Button
              component="a"
              href={there.url}
              target="_blank"
              rel="noopener noreferrer"
              size="compact-sm"
              variant="default"
              className="self-start"
              leftSection={<IconExternalLink size={14} aria-hidden="true" />}
            >
              {ta("see")}
            </Button>
          </div>
        </section>
      ) : (
        <p className="m-0 text-sm">{t("intro")}</p>
      )}
      {there?.outdated && (
        <Alert color="yellow" variant="light" title={ta("outdated")}>
          {t("outdatedBody", { day: medium(there.updated_at) })}
        </Alert>
      )}
      {there?.domain && !there.domain_reached && (
        <Alert color="yellow" variant="light" title={there.domain}>
          {t("domainLost")}
        </Alert>
      )}
      <Visible page={page} />
      <Where page={page} domains={domains} value={domain} error={wrong.domain_id} onChange={setDomain} />
      <Switch
        color="accent"
        checked={follows}
        onChange={(e) => setFollows(e.currentTarget.checked)}
        label={t("follows")}
        description={t("followsHint")}
      />
      <Switch
        color="accent"
        checked={locked}
        onChange={(e) => setLocked(e.currentTarget.checked)}
        label={ta("locked")}
        description={ta("lockedHint")}
      />
      {locked && (
        <PasswordInput
          label={there?.locked ? ta("newPassword") : ta("password")}
          description={there?.locked ? ta("newPasswordHint") : ta("passwordHint")}
          value={password}
          minLength={6}
          maxLength={128}
          autoComplete="new-password"
          error={wrong.password}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      )}
      <DisabledReason reason={locked ? t("listedLocked") : null}>
        <Switch
          color="accent"
          checked={listed && !locked}
          disabled={locked}
          onChange={(e) => setListed(e.currentTarget.checked)}
          label={t("listed")}
          description={t("listedHint")}
        />
      </DisabledReason>
      <DateField
        className="max-w-[260px]"
        label={t("ends")}
        description={t("endsHint")}
        clearable
        value={until}
        error={wrong.expires_at}
        onChange={setUntil}
      />
      {put.error && !wrong.password && !wrong.expires_at && !wrong.domain_id && (
        <Alert color="red" variant="light">
          {wrong.page ?? errorMessage(put.error, tc)}
        </Alert>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {there && (
          <Button
            variant="light"
            color="red"
            className="me-auto"
            leftSection={<IconWorldOff size={16} aria-hidden="true" />}
            loading={remove.isPending}
            onClick={() =>
              void sure("publicPage", { name: page.name }, () =>
                remove.mutate(page.id, { onSuccess: () => notify.saved(), onError: notify.error }),
              )
            }
          >
            {ta("remove")}
          </Button>
        )}
        <DisabledReason reason={why} info={tips(!there ? "put" : there.outdated ? "update" : "keep")}>
          <Button type="submit" disabled={why !== null} loading={put.isPending}>
            {!there ? ta("put") : there.outdated ? t("update") : tc("common.save")}
          </Button>
        </DisabledReason>
      </div>
    </form>
  );
}

/** Where the page opens: on the domain of Bragnan, or on one an administrator keeps for a page. */
function Where({
  page,
  domains,
  value,
  error,
  onChange,
}: {
  page: Page;
  domains: Schemas["PageDomain"][];
  value: string;
  error: string | undefined;
  onChange: (id: string) => void;
}) {
  const t = useTranslations("pages.public");
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  if (domains.length === 0)
    return (
      <p className="m-0 text-xs text-muted">
        {t("domainNone")}{" "}
        {opens(role, "domains") && (
          <Anchor component="button" type="button" size="xs" onClick={() => openSettings("domains")}>
            {t("domainOpen")}
          </Anchor>
        )}
      </p>
    );
  return (
    <Select
      label={t("domain")}
      description={t("domainHint")}
      allowDeselect={false}
      value={value}
      error={error}
      onChange={(id) => id && onChange(id)}
      data={[
        {
          value: ORDINARY,
          label: t("ordinary"),
          hint: t("ordinaryHint"),
          icon: <IconRoute size={15} aria-hidden="true" />,
        },
        ...domains.map((d) => {
          const other = d.taken && d.page_id !== page.id;
          return {
            value: d.id,
            label: d.domain,
            disabled: other,
            icon: <IconWorldWww size={15} aria-hidden="true" />,
            ...(other && { hint: t("domainTaken") }),
          };
        }),
      ]}
    />
  );
}

/** What visitors would see of the page, and what stays out of it: said before it is put there. */
function Visible({ page }: { page: Page }) {
  const t = useTranslations("pages.public");
  const name = useTileName();
  const { seen, kept } = forVisitors(page.tiles);
  const list = (tiles: Page["tiles"]) => (
    <ul className="m-0 mt-1.5 flex list-none flex-wrap gap-1.5 p-0">
      {tiles.map((tile) => (
        <li
          key={tile.id}
          className="flex max-w-full items-center gap-1.5 rounded-lg border border-line px-2 py-1 text-xs"
        >
          {createElement(iconOf(tile.kind), {
            size: 14,
            className: "shrink-0 text-accent",
            "aria-hidden": true,
          })}
          <span className="truncate" dir="auto">
            {name(tile)}
          </span>
        </li>
      ))}
    </ul>
  );
  return (
    <div className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3">
      <section>
        <h3 className="m-0 text-[13px] font-medium">{t("seen")}</h3>
        {page.picture && !page.picture.gone && (
          <p className="m-0 mt-1.5 flex items-center gap-1.5 text-xs">
            <IconPhoto size={14} stroke={1.7} className="shrink-0 text-accent" aria-hidden="true" />
            {t("behind")}
          </p>
        )}
        {seen.length ? list(seen) : <p className="m-0 mt-1 text-xs text-muted">{t("nothing")}</p>}
      </section>
      {kept.length > 0 && (
        <section>
          <h3 className="m-0 text-[13px] font-medium">{t("kept")}</h3>
          <p className="m-0 text-xs text-muted">{t("keptAbout")}</p>
          {list(kept)}
        </section>
      )}
    </div>
  );
}

/** The person's pages on the web, to take them off. Nothing without one. */
export function PublicPages() {
  const t = useTranslations("pages.public");
  const ta = useTranslations("apps.public");
  const format = useFormatter();
  const notify = useNotify();
  const pages = usePublicPages();
  const remove = useRemovePublicPage();
  const sure = useSure();
  if (!pages.data?.length) return null;
  const day = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });
  return (
    <Card id="public-pages" title={t("mine")} intro={ta("mineIntro")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("mine")}>
        {pages.data.map((p) => (
          <li
            key={p.page_id}
            className="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="words min-w-0 text-xs text-muted">
              <a
                href={p.url}
                target="_blank"
                rel="noopener noreferrer"
                className="block text-[13px] font-medium text-ink"
                dir="auto"
              >
                {p.name}
              </a>
              {ta("facts", { since: day(p.created_at), opened: p.opened })}
              {p.locked && ` · ${ta("withPassword")}`}
              {p.expires_at && ` · ${t("until", { day: day(p.expires_at) })}`}
            </span>
            <Tooltip label={ta("remove")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={`${ta("remove")}: ${p.name}`}
                data-does={ta("remove")}
                loading={remove.isPending && remove.variables === p.page_id}
                onClick={() =>
                  void sure("publicPage", { name: p.name }, () =>
                    remove.mutate(p.page_id, { onSuccess: () => notify.saved(), onError: notify.error }),
                  )
                }
              >
                <IconWorldOff size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </li>
        ))}
      </ul>
    </Card>
  );
}
