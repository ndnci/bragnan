"use client";

import { Alert, Badge, Button, Loader, SegmentedControl, Select, TextInput } from "@mantine/core";
import { IconCopy, IconLogout2, IconPlus, IconUserPlus, IconX } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import {
  useAcceptMyInvitation,
  useCreateInvitation,
  useCreateWorkspace,
  useMe,
  useMyInvitations,
  useRemoveMember,
  useRevokeInvitation,
  useSentInvitations,
  useSetMemberRole,
  useWorkspaceMembers,
  type NewInvitation,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { PanelSkeleton, useNotify } from "./ui";

const ROLES = ["admin", "member", "viewer"] as const;
const card = "flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4";

type Workspace = { id: string; kind: string; name: string; role: string };
const manages = (w: Workspace) => w.role === "owner" || w.role === "admin";

/** People (B-012): shared workspaces, their members and roles, and invitations. */
export function PeopleSettings() {
  const { data: me } = useMe();
  if (!me) return <PanelSkeleton />;
  const shared = me.workspaces.filter((w) => w.kind !== "personal");
  return (
    <div className="flex flex-col gap-4">
      <ForMe />
      <Spaces shared={shared} me={me.user.id} />
      <Invite shared={shared.filter(manages)} instanceAdmin={me.user.is_instance_admin} />
      <Sent />
    </div>
  );
}

function ForMe() {
  const t = useTranslations("people");
  const tc = useTranslations();
  const notify = useNotify();
  const mine = useMyInvitations();
  const accept = useAcceptMyInvitation();
  const decline = useRevokeInvitation();
  if (!mine.data?.length) return null;
  return (
    <section className={card} aria-labelledby="people-for-me">
      <h3 id="people-for-me" className="m-0 text-[15px] font-semibold">
        {t("forMe")}
      </h3>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {mine.data.map((i) => (
          <li
            key={i.id}
            className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <span className="text-sm">
              {t("invitedYou", {
                name: i.invited_by_name ?? "",
                place: i.workspace_name ?? t("thisInstance"),
                role: t(`roles.${i.role}`),
              })}
            </span>
            <span className="flex gap-2">
              <Button
                size="xs"
                loading={accept.isPending && accept.variables?.id === i.id}
                onClick={() =>
                  accept.mutate(
                    { id: i.id },
                    {
                      onSuccess: () => notify.saved(t("joined", { place: i.workspace_name ?? "" })),
                      onError: (e) => notify.warn(errorMessage(e, tc)),
                    },
                  )
                }
              >
                {t("accept")}
              </Button>
              <Button
                size="xs"
                variant="default"
                loading={decline.isPending && decline.variables === i.id}
                onClick={() => decline.mutate(i.id)}
              >
                {t("decline")}
              </Button>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Spaces({ shared, me }: { shared: Workspace[]; me: string }) {
  const t = useTranslations("people");
  const [creating, setCreating] = useState(false);
  return (
    <section className={card} aria-labelledby="people-spaces">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 id="people-spaces" className="m-0 text-[15px] font-semibold">
          {t("spaces")}
        </h3>
        {!creating && (
          <Button
            size="xs"
            variant="light"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setCreating(true)}
          >
            {t("newSpace")}
          </Button>
        )}
      </div>
      <p className="m-0 text-sm text-muted">{t("spacesIntro")}</p>
      {creating && <NewSpace onDone={() => setCreating(false)} />}
      {shared.length === 0 && !creating ? (
        <p className="m-0 text-sm text-muted">{t("noSpaces")}</p>
      ) : (
        shared.map((w) => <Space key={w.id} workspace={w} me={me} />)
      )}
    </section>
  );
}

function NewSpace({ onDone }: { onDone: () => void }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const create = useCreateWorkspace();
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"family" | "team">("family");
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate({ name: name.trim(), kind }, { onSuccess: onDone });
  };
  return (
    <form
      className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3"
      onSubmit={submit}
      aria-label={t("newSpace")}
    >
      <TextInput
        size="xs"
        label={t("spaceName")}
        required
        maxLength={120}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={errs.name}
      />
      <SegmentedControl
        size="xs"
        className="self-start"
        aria-label={t("spaceKind")}
        value={kind}
        onChange={(v) => setKind(v as "family" | "team")}
        data={(["family", "team"] as const).map((k) => ({ value: k, label: t(`kinds.${k}`) }))}
      />
      {create.error && !errs.name && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <div className="flex gap-2">
        <Button size="xs" type="submit" loading={create.isPending} disabled={!name.trim()}>
          {t("create")}
        </Button>
        <Button size="xs" variant="default" onClick={onDone}>
          {tc("common.cancel")}
        </Button>
      </div>
    </form>
  );
}

function Space({ workspace, me }: { workspace: Workspace; me: string }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const notify = useNotify();
  const members = useWorkspaceMembers(workspace.id);
  const setRole = useSetMemberRole(workspace.id);
  const remove = useRemoveMember(workspace.id);
  const canManage = manages(workspace);
  const isOwner = workspace.role === "owner";
  const roleOptions = (isOwner ? (["owner", ...ROLES] as const) : ROLES).map((r) => ({
    value: r,
    label: t(`roles.${r}`),
  }));
  const failed = (e: unknown) => notify.warn(Object.values(fieldErrors(e, tc))[0] ?? errorMessage(e, tc));

  return (
    <div
      className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3"
      role="group"
      aria-label={workspace.name}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm font-semibold">{workspace.name}</span>
        <Badge variant="light" color="gray" size="sm">
          {t(`kinds.${workspace.kind as "family" | "team"}`)}
        </Badge>
        <span className="text-xs text-muted">{t("yourRole", { role: t(`roles.${workspace.role}`) })}</span>
      </div>
      {members.isLoading ? (
        <Loader size="xs" />
      ) : (
        <ul
          className="m-0 flex list-none flex-col gap-1 p-0"
          aria-label={t("members", { name: workspace.name })}
        >
          {members.data?.map((m) => {
            const self = m.user_id === me;
            // Admins manage members and viewers; only owners touch other owners and admins' roles above theirs.
            const editable = canManage && !self && (isOwner || m.role !== "owner");
            return (
              <li key={m.user_id} className="flex flex-wrap items-center justify-between gap-2 py-1">
                <span className="min-w-0 text-sm">
                  <span className="font-medium">{m.display_name}</span>{" "}
                  <span className="break-all text-muted">{m.email}</span>
                </span>
                <span className="flex items-center gap-2">
                  {editable ? (
                    <Select
                      size="xs"
                      w={130}
                      aria-label={t("roleOf", { name: m.display_name })}
                      value={m.role}
                      data={roleOptions}
                      allowDeselect={false}
                      onChange={(role) =>
                        role &&
                        role !== m.role &&
                        setRole.mutate(
                          { user: m.user_id, role },
                          { onSuccess: () => notify.saved(t("roleChanged")), onError: failed },
                        )
                      }
                    />
                  ) : (
                    <Badge variant="light" color="gray">
                      {t(`roles.${m.role}`)}
                    </Badge>
                  )}
                  {self ? (
                    <Button
                      size="compact-xs"
                      variant="subtle"
                      color="red"
                      leftSection={<IconLogout2 size={14} aria-hidden="true" />}
                      onClick={() =>
                        remove.mutate(m.user_id, {
                          onSuccess: () => notify.saved(t("left", { place: workspace.name })),
                          onError: failed,
                        })
                      }
                    >
                      {t("leave")}
                    </Button>
                  ) : (
                    editable && (
                      <Button
                        size="compact-xs"
                        variant="subtle"
                        color="red"
                        aria-label={t("removeWho", { name: m.display_name })}
                        onClick={() => remove.mutate(m.user_id, { onError: failed })}
                      >
                        <IconX size={14} aria-hidden="true" />
                      </Button>
                    )
                  )}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function Invite({ shared, instanceAdmin }: { shared: Workspace[]; instanceAdmin: boolean }) {
  const t = useTranslations("people");
  const tc = useTranslations();
  const create = useCreateInvitation();
  const [email, setEmail] = useState("");
  // Until a place is picked, the first shared space the caller manages (it may appear later).
  const [picked, setPlace] = useState<string | null>(null);
  const place = picked ?? shared[0]?.id ?? "";
  const [role, setRole] = useState<string>("member");
  const [created, setCreated] = useState<NewInvitation | null>(null);
  if (!instanceAdmin && shared.length === 0) return null;

  const places = [
    ...shared.map((w) => ({ value: w.id, label: w.name })),
    ...(instanceAdmin ? [{ value: "", label: t("accountOnly") }] : []),
  ];
  const errs = fieldErrors(create.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate(
      { email: email.trim(), workspace_id: place || null, role: place ? role : null },
      {
        onSuccess: (r) => {
          setCreated(r);
          setEmail("");
        },
      },
    );
  };

  return (
    <section className={card} aria-labelledby="people-invite">
      <h3 id="people-invite" className="m-0 text-[15px] font-semibold">
        {t("invite")}
      </h3>
      <p className="m-0 text-sm text-muted">{t("inviteIntro")}</p>
      {created && <CreatedLink created={created} onClose={() => setCreated(null)} />}
      <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("invite")}>
        <div className="grid gap-3 md:grid-cols-3">
          <TextInput
            size="xs"
            type="email"
            label={t("email")}
            required
            autoComplete="off"
            value={email}
            onChange={(e) => setEmail(e.currentTarget.value)}
            error={errs.email}
          />
          <Select
            size="xs"
            label={t("place")}
            value={place}
            data={places}
            allowDeselect={false}
            onChange={(v) => setPlace(v ?? "")}
            error={errs.workspace_id}
          />
          <Select
            size="xs"
            label={t("role")}
            value={role}
            disabled={!place}
            data={ROLES.map((r) => ({ value: r, label: t(`roles.${r}`) }))}
            allowDeselect={false}
            onChange={(v) => setRole(v ?? "member")}
            error={errs.role}
          />
        </div>
        {create.error && !Object.keys(errs).length && (
          <Alert color="red" variant="light">
            {errorMessage(create.error, tc)}
          </Alert>
        )}
        <Button
          size="xs"
          type="submit"
          className="self-start"
          loading={create.isPending}
          disabled={!email.trim()}
          leftSection={<IconUserPlus size={14} aria-hidden="true" />}
        >
          {t("createLink")}
        </Button>
      </form>
    </section>
  );
}

function CreatedLink({ created, onClose }: { created: NewInvitation; onClose: () => void }) {
  const t = useTranslations("people");
  const notify = useNotify();
  return (
    <Alert
      variant="light"
      color="teal"
      withCloseButton
      closeButtonLabel={t("close")}
      onClose={onClose}
      title={t("linkReady", { email: created.invitation.email })}
    >
      <div className="flex flex-col gap-2">
        <span className="text-sm">{t("linkHelp")}</span>
        <div className="flex items-center gap-2">
          <code
            className="min-w-0 flex-1 break-all rounded-lg border border-line bg-surface px-2 py-1 text-xs"
            data-testid="invitation-link"
          >
            {created.link}
          </code>
          <Button
            size="compact-xs"
            variant="subtle"
            aria-label={t("copyLink")}
            onClick={() =>
              void navigator.clipboard.writeText(created.link).then(
                () => notify.saved(t("copied")),
                () => notify.warn(t("copyFailed")),
              )
            }
          >
            <IconCopy size={14} aria-hidden="true" />
          </Button>
        </div>
      </div>
    </Alert>
  );
}

function Sent() {
  const t = useTranslations("people");
  const format = useFormatter();
  const sent = useSentInvitations();
  const revoke = useRevokeInvitation();
  const waiting = sent.data ?? [];
  if (!waiting.length) return null;
  return (
    <section className={card} aria-labelledby="people-sent">
      <h3 id="people-sent" className="m-0 text-[15px] font-semibold">
        {t("sent")}
      </h3>
      <ul className="m-0 flex list-none flex-col gap-1 p-0">
        {waiting.map((i) => (
          <li key={i.id} className="flex flex-wrap items-center justify-between gap-2 py-1">
            <span className="min-w-0 text-sm">
              <span className="break-all font-medium">{i.email}</span>{" "}
              <span className="text-muted">
                {i.workspace_name
                  ? t("sentTo", { place: i.workspace_name, role: t(`roles.${i.role}`) })
                  : t("accountOnly")}
                {" · "}
                {t("expires", { date: format.dateTime(new Date(i.expires_at), { dateStyle: "medium" }) })}
              </span>
            </span>
            <Button
              size="compact-xs"
              variant="subtle"
              color="red"
              loading={revoke.isPending && revoke.variables === i.id}
              onClick={() => revoke.mutate(i.id)}
            >
              {t("revoke")}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}
