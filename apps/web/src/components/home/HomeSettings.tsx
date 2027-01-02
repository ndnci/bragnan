"use client";

import { ActionIcon, Button, TextInput, Tooltip } from "@mantine/core";
import {
  IconAdjustments,
  IconDoorExit,
  IconEye,
  IconHandClick,
  IconHome,
  IconPlugConnected,
  IconPlugConnectedX,
  IconPlus,
  IconTrash,
  IconUserMinus,
  IconUsers,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { createElement, useState } from "react";
import { HOME_ROLES, mayIn, type ConnectedHome, type GivenRole, type HomeShares } from "@bragnan/client/home";
import { useMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import {
  useCreateHome,
  useDeleteHome,
  useHomeShares,
  useLeaveHome,
  useRemoveHub,
  useRenameHome,
  useShareHome,
  useStopSharingHome,
} from "@/lib/home";
import { usePhone } from "@/lib/screen";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { Alert } from "../Alert";
import { Avatar } from "../Avatar";
import { ServiceMark } from "../BrandLogo";
import { Explained, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { brandOf } from "../panels/ApisSettings";
import { ListSkeleton, useNotify } from "../panels/ui";
import { Select } from "../Select";
import { SideTabs, type SideTab } from "../SideTabs";
import { WorkspaceIcon } from "../WorkspaceIcon";

type Tab = "systems" | "people" | "home";

/** What a home gathers, who opens it, and the home itself. Who does not manage it only sees the last one. */
export function HomeSettings({
  home,
  onConnect,
  onClose,
}: {
  home: ConnectedHome;
  onConnect: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("homes.settings");
  const phone = usePhone();
  const [tab, setTab] = useState<Tab | null>(null);
  const tabs: SideTab<Tab>[] = [
    { id: "systems", label: t("systems"), icon: IconPlugConnected },
    { id: "people", label: t("people"), icon: IconUsers },
    { id: "home", label: t("home"), icon: IconAdjustments },
  ];
  const manages = mayIn(home, "manage");
  return (
    <FormModal
      opened
      onClose={onClose}
      title={t("title", { name: home.name })}
      size={manages ? "xl" : "md"}
      fullScreen={phone && manages}
    >
      {manages ? (
        <SideTabs label={t("title", { name: home.name })} tabs={tabs} value={tab} onChange={setTab}>
          {(shown) =>
            shown === "systems" ? (
              <Systems home={home} onConnect={onConnect} />
            ) : shown === "people" ? (
              <People home={home} onClose={onClose} />
            ) : (
              <ThisHome home={home} onClose={onClose} />
            )
          }
        </SideTabs>
      ) : (
        <ThisHome home={home} onClose={onClose} />
      )}
    </FormModal>
  );
}

function Systems({ home, onConnect }: { home: ConnectedHome; onConnect: () => void }) {
  const t = useTranslations("homes.settings");
  const tips = useTranslations("tips.home");
  const notify = useNotify();
  const sure = useSure();
  const openSettings = useUi((s) => s.openSettings);
  const remove = useRemoveHub(home.id);
  return (
    <div className="flex flex-col items-start gap-4">
      <p className="m-0 text-sm text-muted">{t("systemsAbout")}</p>
      {home.hubs.length > 0 && (
        <ul className="m-0 flex w-full list-none flex-col gap-2 p-0" aria-label={t("systems")}>
          {home.hubs.map((h) => (
            <li
              key={h.number}
              className="flex items-center gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <ServiceMark brand={brandOf(h.service)} name={h.name} size={24} />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" dir="auto">
                  {h.name}
                </span>
                <span className="block text-xs text-muted">
                  {h.mine ? t("byYou") : t("by", { name: h.connected_by })}
                </span>
              </span>
              {!h.commands && (
                <InfoBadge size="sm" variant="light" color="gray" tt="none" info={t("readsAbout")}>
                  {t("reads")}
                </InfoBadge>
              )}
              {h.mine && (
                <Explained info={tips("connection")}>
                  <Button size="compact-sm" variant="default" onClick={() => openSettings("apis")}>
                    {t("connection")}
                  </Button>
                </Explained>
              )}
              <Tooltip label={t("remove", { name: h.name })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("remove", { name: h.name })}
                  loading={remove.isPending && remove.variables === h.number}
                  onClick={() =>
                    void sure("homeSystem", { name: h.name }, () =>
                      remove.mutate(h.number, { onError: notify.error }),
                    )
                  }
                >
                  <IconPlugConnectedX size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      <Explained info={tips("connect")}>
        <Button size="sm" leftSection={<IconPlus size={16} aria-hidden="true" />} onClick={onConnect}>
          {t("add")}
        </Button>
      </Explained>
    </div>
  );
}

const ROLE_ICONS = { see: IconEye, command: IconHandClick, manage: IconAdjustments } as const;
const isGiven = (v: string | null): v is GivenRole => HOME_ROLES.some((r) => r === v);

/** What can be given: only who made the home says who manages it. */
function useRoles(own: boolean) {
  const t = useTranslations("homes.roles");
  return HOME_ROLES.filter((r) => own || r !== "manage").map((value) => ({
    value,
    label: t(`${value}.name`),
    hint: t(`${value}.about`),
    icon: createElement(ROLE_ICONS[value], { size: 15, "aria-hidden": true }),
  }));
}

/** A person with their photo, or a space with its own mark. */
function Mark({ who }: { who: HomeShares["candidates"][number] | HomeShares["shares"][number] }) {
  const space = useMe().data?.workspaces.find((w) => w.id === who.workspace_id);
  return space ? (
    <WorkspaceIcon workspace={space} size={26} />
  ) : (
    <Avatar name={who.name} avatar={who.avatar} size={26} />
  );
}

function People({ home, onClose }: { home: ConnectedHome; onClose: () => void }) {
  const t = useTranslations("homes.people");
  const tr = useTranslations("homes.roles");
  const ts = useTranslations("pages.share");
  const tips = useTranslations("tips");
  const tc = useTranslations();
  const notify = useNotify();
  const sure = useSure();
  const openSettings = useUi((s) => s.openSettings);
  const own = home.role === "own";
  const roles = useRoles(own);
  const found = useHomeShares(home.id);
  const share = useShareHome(home.id);
  const stop = useStopSharingHome(home.id);
  const [who, setWho] = useState<string | null>(null);
  const [role, setRole] = useState<GivenRole>("command");
  if (found.isError && !found.data) return <Alert color="red">{errorMessage(found.error, tc)}</Alert>;
  if (!found.data) return <ListSkeleton rows={2} />;
  const { shares, candidates } = found.data;
  const option = (c: (typeof candidates)[number]) => ({
    value: (c.workspace_id ?? c.user_id)!,
    label: c.name,
    icon: <Mark who={c} />,
    ...(c.workspace_id && { hint: ts("whole") }),
  });
  const spaces = candidates.filter((c) => c.workspace_id);
  const persons = candidates.filter((c) => c.user_id);
  const chosen = candidates.find((c) => (c.workspace_id ?? c.user_id) === who);
  return (
    <div className="flex flex-col gap-5">
      <p className="m-0 text-sm text-muted">{t("about")}</p>
      {candidates.length > 0 ? (
        <form
          className="flex flex-wrap items-end gap-2"
          aria-label={t("letIn")}
          onSubmit={(e) => {
            e.preventDefault();
            if (!chosen) return;
            share.mutate(
              { user_id: chosen.user_id, workspace_id: chosen.workspace_id, role },
              { onSuccess: () => setWho(null), onError: notify.error },
            );
          }}
        >
          <Select
            className="min-w-0 flex-[2_1_200px]"
            label={ts("with")}
            placeholder={ts("withWho")}
            value={chosen ? who : null}
            onChange={setWho}
            data={[
              ...(spaces.length ? [{ group: ts("spaces"), items: spaces.map(option) }] : []),
              ...(persons.length ? [{ group: ts("persons"), items: persons.map(option) }] : []),
            ]}
          />
          <Select
            className="min-w-0 flex-[1_1_150px]"
            label={ts("right")}
            allowDeselect={false}
            value={role}
            onChange={(v) => isGiven(v) && setRole(v)}
            data={roles}
          />
          <SubmitButton disabled={!chosen} reason={ts("needsWho")} loading={share.isPending}>
            {t("letIn")}
          </SubmitButton>
        </form>
      ) : (
        shares.length === 0 && (
          <Alert color="blue" variant="light" title={ts("alone")}>
            <div className="flex flex-col items-start gap-2">
              {t("alone")}
              <Explained info={tips("pages.invite")}>
                <Button
                  size="compact-sm"
                  variant="default"
                  onClick={() => {
                    onClose();
                    openSettings("people");
                  }}
                >
                  {ts("invite")}
                </Button>
              </Explained>
            </div>
          </Alert>
        )
      )}
      {shares.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("open")}>
          {shares.map((s) => (
            <li key={s.id} className="flex items-center gap-2.5 text-sm">
              <Mark who={s} />
              <span className="min-w-0 flex-1">
                <span className="block truncate" dir="auto">
                  {s.name}
                </span>
                {s.workspace_id && <span className="block text-xs text-muted">{ts("whole")}</span>}
              </span>
              {s.role === "manage" && !own ? (
                <span className="text-xs text-muted">{tr("manage.name")}</span>
              ) : (
                <>
                  <Select
                    size="xs"
                    w={140}
                    aria-label={ts("rightOf", { name: s.name })}
                    allowDeselect={false}
                    value={s.role}
                    data={roles}
                    onChange={(v) =>
                      isGiven(v) &&
                      share.mutate(
                        { user_id: s.user_id, workspace_id: s.workspace_id, role: v },
                        { onError: notify.error },
                      )
                    }
                  />
                  <Tooltip label={ts("stop", { name: s.name })}>
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      aria-label={ts("stop", { name: s.name })}
                      loading={stop.isPending && stop.variables === s.id}
                      onClick={() =>
                        void sure("homeShare", { name: s.name }, () =>
                          stop.mutate(s.id, { onError: notify.error }),
                        )
                      }
                    >
                      <IconUserMinus size={16} aria-hidden="true" />
                    </ActionIcon>
                  </Tooltip>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function ThisHome({ home, onClose }: { home: ConnectedHome; onClose: () => void }) {
  const t = useTranslations("homes.settings");
  const tr = useTranslations("homes.roles");
  const tips = useTranslations("tips.home");
  const tc = useTranslations();
  const notify = useNotify();
  const sure = useSure();
  const go = useUi((s) => s.go);
  const rename = useRenameHome(home.id);
  const remove = useDeleteHome(home.id);
  const leave = useLeaveHome(home.id);
  const [name, setName] = useState(home.name);
  const wrong = rename.error ? fieldErrors(rename.error, tc) : {};
  const gone = () => {
    onClose();
    go({ panel: "home" });
  };
  const given = isGiven(home.role) ? home.role : null;
  return (
    <div className="flex flex-col gap-5">
      {home.owner && given && (
        <p className="m-0 text-sm">
          {t("of", { name: home.owner })} <span className="text-muted">{tr(`${given}.about`)}</span>
        </p>
      )}
      {mayIn(home, "manage") && (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            rename.mutate(name, {
              onSuccess: () => notify.saved(),
              onError: (err) => Object.keys(fieldErrors(err, tc)).length === 0 && notify.error(err),
            });
          }}
        >
          <TextInput
            className="min-w-0 flex-[1_1_220px]"
            label={t("name")}
            required
            maxLength={80}
            value={name}
            error={wrong.name}
            onChange={(e) => setName(e.currentTarget.value)}
          />
          <SubmitButton
            disabled={!name.trim() || name.trim() === home.name}
            reason={name.trim() ? t("sameName") : undefined}
            loading={rename.isPending}
          >
            {tc("common.save")}
          </SubmitButton>
        </form>
      )}
      {home.role === "own" ? (
        <div className="flex flex-col items-start gap-2 border-t border-line pt-4">
          <p className="m-0 text-sm text-muted">{t("deleteAbout")}</p>
          <Explained info={tips("remove")}>
            <Button
              size="sm"
              variant="light"
              color="red"
              leftSection={<IconTrash size={16} aria-hidden="true" />}
              loading={remove.isPending}
              onClick={() =>
                void sure("home", { name: home.name }, () =>
                  remove.mutate(undefined, { onSuccess: gone, onError: notify.error }),
                )
              }
            >
              {t("delete")}
            </Button>
          </Explained>
        </div>
      ) : (
        <div className="flex flex-col items-start gap-2">
          <p className="m-0 text-sm text-muted">{t("leaveAbout")}</p>
          <Explained info={tips("leave")}>
            <Button
              size="sm"
              variant="default"
              leftSection={<IconDoorExit size={16} aria-hidden="true" />}
              loading={leave.isPending}
              onClick={() =>
                void sure("homeLeave", { name: home.name }, () =>
                  leave.mutate(undefined, { onSuccess: gone, onError: notify.error }),
                )
              }
            >
              {t("leave")}
            </Button>
          </Explained>
        </div>
      )}
    </div>
  );
}

/** Another home: its name, then its systems. */
export function NewHome({ onClose }: { onClose: () => void }) {
  const t = useTranslations("homes.settings");
  const tc = useTranslations();
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const create = useCreateHome();
  const [name, setName] = useState("");
  const wrong = create.error ? fieldErrors(create.error, tc) : {};
  return (
    <FormModal opened onClose={onClose} title={t("new")} size="sm">
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          create.mutate(name, {
            onSuccess: (home) => {
              onClose();
              go({ panel: "home", home: home.id });
            },
            onError: (err) => Object.keys(fieldErrors(err, tc)).length === 0 && notify.error(err),
          });
        }}
      >
        <TextInput
          data-autofocus
          label={t("name")}
          placeholder={t("nameExample")}
          leftSection={<IconHome size={16} aria-hidden="true" />}
          required
          maxLength={80}
          value={name}
          error={wrong.name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <FormActions onCancel={onClose}>
          <SubmitButton disabled={!name.trim()} loading={create.isPending}>
            {t("create")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}
