"use client";

import { Button, Loader, Switch, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowBack,
  IconCircleCheck,
  IconHomeLink,
  IconPencil,
  IconPlus,
  IconRefresh,
  IconRouter,
  IconServer,
  IconShieldLock,
  IconTrash,
  IconAlertTriangle,
  type Icon,
} from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { FormModal } from "@/components/FormModal";
import { Select } from "@/components/Select";
import { opens } from "@/lib/access";
import {
  useCheckWayOut,
  useDeleteWayOut,
  useMe,
  useUpdateWayOut,
  useWaysOut,
  type WayOut,
  type WayOutDevice,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { nameOf } from "@/lib/reference";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import {
  needsTunnel,
  ownChoices,
  serviceOf,
  waysOutServices,
  type WayOutService,
} from "@bragnan/client/waysOut";
import { GuideLink, InfoBadge, WordBadge, Explained } from "../Explain";
import { Card, ListSkeleton, useNotify } from "./ui";
import { WayOutForm } from "./WayOutForm";

const ICONS: Record<string, Icon> = {
  home_tailscale: IconHomeLink,
  home_router: IconRouter,
  home_pi: IconServer,
};

/** A drawing for each kind: these brands do not lend their logo without being asked. */
export function WayMark({ service, size = 20 }: { service: string; size?: number }) {
  const Mark = ICONS[service] ?? (serviceOf(service)?.own ? IconServer : IconShieldLock);
  return <Mark size={size} className="shrink-0 text-accent" aria-hidden="true" />;
}

/** What a service is called: a brand has one name, the others are named by the catalogs. */
export function useServiceName() {
  const t = useTranslations("waysOut.services");
  return (s: WayOutService): string =>
    s.name ?? t(`${s.id as "home_tailscale" | "home_router" | "home_pi" | "own_proxy" | "other_vpn"}.name`);
}

export function CostBadge({ cost, plain }: { cost: WayOutService["cost"]; plain?: boolean }) {
  const t = useTranslations("waysOut");
  if (!cost) return null;
  const look = { size: "sm", variant: "light", color: { free: "teal", limits: "blue", paid: "gray" }[cost] };
  // An option of a list is one stop for the keyboard: what the word means is on the card, once chosen.
  if (plain) return <WordBadge {...look}>{t(cost)}</WordBadge>;
  return (
    <InfoBadge info={t(`${cost}Info`)} {...look}>
      {t(cost)}
    </InfoBadge>
  );
}

type Open = { at: "form"; way?: WayOut; service?: string } | { at: "check"; way: WayOut };

/** My Bragnan → Ways out (ADR-0137): the address sites see instead of the server's. */
export const WaysOutSettings = () => <Ways instance={false} />;
/** Administration → Ways out: those of everyone. */
export const SharedWaysOutSettings = () => <Ways instance />;

function Ways({ instance }: { instance: boolean }) {
  const t = useTranslations("waysOut");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useWaysOut();
  const check = useCheckWayOut();
  const [open, setOpen] = useState<Open | null>(null);
  const mine = data?.ways.filter((w) => w.instance === instance) ?? [];
  const given = instance ? [] : (data?.ways.filter((w) => w.instance && w.enabled) ?? []);
  const verify = (way: WayOut) => {
    setOpen({ at: "check", way });
    check.reset();
    check.mutate(way.id);
  };
  const close = () => setOpen(null);
  const title = t(instance ? "sharedTitle" : "title");
  return (
    <div className="flex flex-col gap-4">
      <Card
        id="ways-out"
        title={title}
        intro={instance ? `${t("intro")} ${t("sharedIntro")}` : t("intro")}
        actions={
          mine.length > 0 && (
            <Button size="xs" leftSection={<IconPlus size={14} />} onClick={() => setOpen({ at: "form" })}>
              {t("add")}
            </Button>
          )
        }
      >
        {isLoading ? (
          <ListSkeleton rows={2} />
        ) : error ? (
          <Alert color="red" variant="light">
            <div className="flex flex-wrap items-center gap-3">
              {errorMessage(error, tc)}
              <Button size="xs" variant="default" onClick={() => refetch()}>
                {tc("common.retry")}
              </Button>
            </div>
          </Alert>
        ) : mine.length === 0 ? (
          <Start tunnels={!!data?.tunnels} onPick={(service) => setOpen({ at: "form", service })} />
        ) : (
          <>
            <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={title}>
              {mine.map((w) => (
                <WayRow
                  key={w.id}
                  way={w}
                  onEdit={() => setOpen({ at: "form", way: w })}
                  onCheck={() => verify(w)}
                />
              ))}
            </ul>
            {mine.length > 1 && <p className="m-0 text-xs text-muted">{t("order")}</p>}
          </>
        )}
        <GuideLink page="docs/guide/ways-out" />
      </Card>
      {given.length > 0 && (
        <Card id="ways-out-shared" title={t("fromInstance")} intro={t("fromInstanceIntro")}>
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("fromInstance")}>
            {given.map((w) => (
              <WayRow key={w.id} way={w} />
            ))}
          </ul>
        </Card>
      )}
      <FormModal
        opened={open !== null}
        onClose={close}
        title={
          open?.at === "check"
            ? t("checkOf", { name: open.way.label })
            : open?.way
              ? t("editOf", { name: open.way.label })
              : t("add")
        }
      >
        {open?.at === "form" && (
          <WayOutForm
            way={open.way}
            service={open.service}
            instance={instance}
            tunnels={!!data?.tunnels}
            onCancel={close}
            onSaved={verify}
          />
        )}
        {open?.at === "check" && (
          <CheckResult
            name={open.way.label}
            way={check.data?.way}
            devices={check.data?.devices ?? []}
            pending={check.isPending}
            error={check.error}
            onAgain={() => verify(open.way)}
            onEdit={() => setOpen({ at: "form", way: check.data?.way ?? open.way })}
            onClose={close}
          />
        )}
      </FormModal>
    </div>
  );
}

/** Nothing yet: the person's own connection, which is free, one press away. */
function Start({ tunnels, onPick }: { tunnels: boolean; onPick: (service?: string) => void }) {
  const t = useTranslations("waysOut");
  const name = useServiceName();
  const homes = waysOutServices.filter((s) => s.id.startsWith("home_"));
  return (
    <div className="flex flex-col gap-3">
      <div>
        <p className="m-0 text-sm font-medium">{t("start")}</p>
        <p className="m-0 mt-0.5 text-xs text-muted">{t("startHint")}</p>
      </div>
      {!tunnels && <TunnelsMissing />}
      <ul className="m-0 grid list-none gap-3 p-0 sm:grid-cols-3" aria-label={t("own")}>
        {homes.map((s) => (
          <li key={s.id} className="flex">
            <button
              type="button"
              className="flex w-full cursor-pointer flex-col gap-2 rounded-xl border border-line bg-surface p-3 text-start text-ink hover:border-accent disabled:cursor-not-allowed disabled:opacity-60 disabled:hover:border-line"
              disabled={!tunnels}
              data-reason-shown
              onClick={() => onPick(s.id)}
            >
              <span className="flex w-full items-center justify-between gap-2">
                <WayMark service={s.id} size={22} />
                <CostBadge cost={s.cost} plain />
              </span>
              <span className="text-[13px] font-medium">{name(s)}</span>
              <span className="text-xs text-muted">
                {t(`services.${s.id as "home_tailscale" | "home_router" | "home_pi"}.about`)}
              </span>
            </button>
          </li>
        ))}
      </ul>
      <Button size="xs" variant="default" className="self-start" onClick={() => onPick()}>
        {t("others")}
      </Button>
    </div>
  );
}

/** Tailscale and WireGuard need a part of the server that is installed apart. */
export function TunnelsMissing() {
  const t = useTranslations("waysOut");
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  const admin = opens(role, "server");
  return (
    <Alert color="yellow" variant="light" role="note">
      <div className="flex flex-wrap items-center gap-3">
        <span className="min-w-0 flex-1 basis-[220px]">
          {t("tunnelsMissing")} {!admin && t("tunnelsAsk")}
        </span>
        {admin && (
          <Button size="compact-sm" variant="default" onClick={() => openSettings("server")}>
            {t("tunnelsInstall")}
          </Button>
        )}
      </div>
    </Alert>
  );
}

const REASONS = [
  "unchecked",
  "ok",
  "same_address",
  "unreachable",
  "login",
  "site",
  "address",
  "protocol",
  "device",
  "device_off",
] as const;

function useWhy() {
  const t = useTranslations("waysOut.why");
  return (status: string) => t(REASONS.find((r) => r === status) ?? "unreachable");
}

const stateOf = (w: WayOut) =>
  !w.enabled
    ? "off"
    : w.status === "ok" || w.status === "unchecked" || w.status === "same_address" || w.status === "device"
      ? w.status
      : "failed";
const COLORS = {
  off: "gray",
  unchecked: "gray",
  ok: "teal",
  same_address: "red",
  device: "orange",
  failed: "red",
} as const;

/** Something is still to be chosen, or it does not work. */
const alertOf = (w: WayOut) => (stateOf(w) === "device" ? "yellow" : "red");

/** "Sites see 203.0.113.7 (France)". */
function useSeen() {
  const t = useTranslations("waysOut");
  const locale = useLocale();
  return (w: WayOut, found?: boolean) => {
    if (!w.seen_address) return null;
    const country = w.seen_country && nameOf("region", w.seen_country, locale);
    return country
      ? t(found ? "foundIn" : "seenIn", { address: w.seen_address, country })
      : t(found ? "found" : "seen", { address: w.seen_address });
  };
}

/** One of them. Without `onEdit`, it is only shown: an administrator set it up. */
function WayRow({ way: w, onEdit, onCheck }: { way: WayOut; onEdit?: () => void; onCheck?: () => void }) {
  const t = useTranslations("waysOut");
  const ago = useRelativeTime();
  const notify = useNotify();
  const why = useWhy();
  const seen = useSeen();
  const update = useUpdateWayOut();
  const remove = useDeleteWayOut();
  const state = stateOf(w);
  const wrong = state === "failed" || state === "same_address" || state === "device";
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      {/*
        Its state is at the top, at the end of the line, above the buttons. On a phone, the name has the next line for
        itself: beside a long state, it would have no room.
      */}
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2 sm:flex-nowrap">
        <WayMark service={w.service} size={22} />
        <div className="order-1 min-w-0 basis-full sm:order-none sm:flex-1 sm:basis-0">
          <b className="text-[13px] font-medium [overflow-wrap:anywhere]">{w.label}</b>
          {w.status === "ok" && w.seen_address && (
            <small className="block text-[11px] text-muted [overflow-wrap:anywhere]">
              {seen(w)}
              {w.checked_at && ` · ${t("checkedAt", { date: ago(w.checked_at) })}`}
            </small>
          )}
          <small className="block text-[11px] text-muted">
            {w.uses.map((u) => t(`use.${u}`)).join(" · ")}
            {" · "}
            {ownChoices(w)
              ? t("ownShort")
              : w.rule === "sites"
                ? t("sitesShort", { count: w.sites.length })
                : t(`rules.${w.rule}`)}
          </small>
        </div>
        <div className="contents shrink-0 flex-col items-end gap-2 sm:flex">
          <InfoBadge
            info={why(w.status)}
            size="sm"
            variant="dot"
            color={COLORS[state]}
            className="ms-auto shrink-0"
            data-testid="way-out-status"
          >
            {t(`status.${state}`)}
          </InfoBadge>
          {onEdit && (
            // On a phone, without their icons, they stay on one line in every language.
            <div className="order-2 flex basis-full flex-wrap items-center gap-2 sm:order-none sm:basis-auto">
              <Switch
                color="accent"
                aria-label={t("enabled", { name: w.label })}
                checked={w.enabled}
                disabled={update.isPending}
                onChange={(e) =>
                  update.mutate(
                    { id: w.id, body: { enabled: e.currentTarget.checked } },
                    { onError: notify.error },
                  )
                }
              />
              <Button
                size="compact-sm"
                variant="default"
                classNames={{ section: "max-sm:hidden" }}
                leftSection={<IconPencil size={14} aria-hidden="true" />}
                aria-label={t("editOf", { name: w.label })}
                onClick={onEdit}
              >
                {t("edit")}
              </Button>
              <Button
                size="compact-sm"
                variant="default"
                classNames={{ section: "max-sm:hidden" }}
                leftSection={<IconRefresh size={14} aria-hidden="true" />}
                aria-label={t("checkOf", { name: w.label })}
                onClick={onCheck}
              >
                {t("check")}
              </Button>
              <Tooltip label={t("remove", { name: w.label })}>
                <Button
                  size="compact-sm"
                  variant="subtle"
                  color="red"
                  px={6}
                  aria-label={t("remove", { name: w.label })}
                  loading={remove.isPending}
                  onClick={async () => {
                    const asked = {
                      message: t("removeConfirm", { name: w.label }),
                      confirmLabel: t("remove", { name: w.label }),
                    };
                    if (await confirmAction(asked)) remove.mutate(w.id, { onError: notify.error });
                  }}
                >
                  <IconTrash size={14} aria-hidden="true" />
                </Button>
              </Tooltip>
            </div>
          )}
        </div>
      </div>
      {wrong && w.enabled && (
        <Alert
          color={alertOf(w)}
          variant="light"
          role="note"
          p="xs"
          icon={<IconAlertTriangle size={16} aria-hidden="true" />}
        >
          {why(w.status)}
        </Alert>
      )}
    </li>
  );
}

/** What a check saw, and what to do about it. */
function CheckResult({
  name,
  way,
  devices,
  pending,
  error,
  onAgain,
  onEdit,
  onClose,
}: {
  name: string;
  way: WayOut | undefined;
  devices: WayOutDevice[];
  pending: boolean;
  error: unknown;
  onAgain: () => void;
  onEdit: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("waysOut");
  const tc = useTranslations();
  const why = useWhy();
  const seen = useSeen();
  if (pending || (!way && !error))
    return (
      <div role="status" className="flex flex-col items-center gap-3 py-8 text-center">
        <Loader size={28} aria-hidden="true" />
        <p className="m-0 text-sm font-medium [overflow-wrap:anywhere]">{t("checking", { name })}</p>
        <p className="m-0 text-xs text-muted">{t("checkingHint")}</p>
      </div>
    );
  const works = way?.status === "ok";
  const toChoose = way?.kind === "tailscale" && way.status.startsWith("device");
  return (
    <div className="flex flex-col gap-4">
      <Alert
        role="status"
        variant="light"
        color={works ? "teal" : way ? alertOf(way) : "red"}
        icon={
          works ? (
            <IconCircleCheck size={18} aria-hidden="true" />
          ) : (
            <IconAlertTriangle size={18} aria-hidden="true" />
          )
        }
        title={
          <span className="[overflow-wrap:anywhere]">
            {way ? (works ? seen(way, true) : why(way.status)) : errorMessage(error, tc)}
          </span>
        }
      >
        {works && t(way.on_failure === "server" ? "onFailureHint.server" : "never")}
      </Alert>
      {way && toChoose && <Devices key={way.id} way={way} devices={devices} onChosen={onAgain} />}
      <div className="flex flex-wrap justify-end gap-2">
        {works ? (
          <Button onClick={onClose}>{t("close")}</Button>
        ) : (
          <>
            <Button variant="subtle" color="gray" onClick={onClose}>
              {tc("common.close")}
            </Button>
            <Button
              variant="default"
              leftSection={<IconArrowBack size={14} aria-hidden="true" />}
              onClick={onEdit}
            >
              {t("edit")}
            </Button>
            {/* Choosing a device checks again by itself. */}
            {!(toChoose && devices.length > 0) && (
              <Button leftSection={<IconRefresh size={14} aria-hidden="true" />} onClick={onAgain}>
                {t("again")}
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

/** The devices at home that let others go out by them, to choose one. */
function Devices({ way, devices, onChosen }: { way: WayOut; devices: WayOutDevice[]; onChosen: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("waysOut");
  const tc = useTranslations();
  const notify = useNotify();
  const update = useUpdateWayOut();
  const [device, setDevice] = useState<string | null>(
    way.exit_node ?? (devices.length === 1 ? devices[0]!.address : null),
  );
  if (devices.length === 0)
    return way.status === "device" ? <p className="m-0 text-sm">{t("deviceNone")}</p> : null;
  return (
    <div className="flex flex-col gap-3">
      <Select
        label={t("device")}
        description={t("deviceHint")}
        placeholder={tc("views.choose")}
        value={device}
        onChange={setDevice}
        allowDeselect={false}
        data={devices.map((d) => ({
          value: d.address,
          label: d.name,
          hint: [d.system, d.address].filter(Boolean).join(" · "),
          badge: d.online ? undefined : (
            <WordBadge size="sm" variant="light" color="gray">
              {t("deviceOff")}
            </WordBadge>
          ),
        }))}
      />
      {device && (
        <Explained info={tips("wayOut")}>
          <Button
            className="self-start"
            loading={update.isPending}
            onClick={() =>
              update.mutate(
                { id: way.id, body: { exit_node: device } },
                { onSuccess: onChosen, onError: notify.error },
              )
            }
          >
            {t("deviceUse")}
          </Button>
        </Explained>
      )}
    </div>
  );
}

/** Whether a service can be used here: Tailscale and WireGuard ask for the tunnels. */
export const usable = (s: WayOutService, tunnels: boolean) => tunnels || s.kinds.some((k) => !needsTunnel(k));
