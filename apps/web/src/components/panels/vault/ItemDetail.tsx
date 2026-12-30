"use client";

import { ActionIcon, Button, RingProgress, Tooltip } from "@mantine/core";
import {
  IconApi,
  IconChevronRight,
  IconCopy,
  IconCopyPlus,
  IconCreditCard,
  IconExternalLink,
  IconEye,
  IconEyeOff,
  IconPencil,
  IconPlugConnected,
  IconRobot,
  IconTrash,
  IconUserPlus,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useDeleteVaultItem,
  useRevealVaultItem,
  useShareVaultItem,
  useUnshareVaultItem,
  useUpdateVaultItem,
  useVaultCode,
  useVaultItem,
  type VaultKind,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { Avatar, type AvatarLook } from "../../Avatar";
import { DisabledReason, SubmitButton, WordBadge, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { kindFields, VIRTUAL_CARD_TAG } from "./kinds";
import { Select } from "../../Select";

/** Copies text, telling the person whether it worked (the browser may refuse). */
function useCopy() {
  const t = useTranslations("vault");
  const notify = useNotify();
  return async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      notify.saved(t("copied"));
    } catch {
      notify.warn(t("copyFailed"));
    }
  };
}

/** Every value of an item under the name of its line: `extra.<id>` for a field the person added. */
const valuesOf = (r: {
  fields: Record<string, unknown>;
  extra: Record<string, unknown>;
}): Record<string, unknown> => ({
  ...r.fields,
  ...Object.fromEntries(Object.entries(r.extra ?? {}).map(([id, value]) => [`extra.${id}`, value])),
});

/** How long revealed values stay on screen. */
const SHOW_FOR_MS = 30_000;

export function ItemDetail({
  id,
  onEdit,
  onDuplicate,
  onDeleted,
}: {
  id: string;
  onEdit: () => void;
  onDuplicate: () => void;
  onDeleted: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("vault");
  const format = useFormatter();
  const ago = useRelativeTime();
  const notify = useNotify();
  const toClipboard = useCopy();
  const detail = useVaultItem(id);
  const reveal = useRevealVaultItem();
  const remove = useDeleteVaultItem();
  const keep = useUpdateVaultItem();
  const [shown, setShown] = useState<Record<string, unknown> | null>(null);

  // Revealed values disappear on their own.
  useEffect(() => {
    if (!shown) return;
    const timer = setTimeout(() => setShown(null), SHOW_FOR_MS);
    return () => clearTimeout(timer);
  }, [shown]);

  if (detail.isLoading) return <PanelSkeleton />;
  if (!detail.data) return <Empty>{t("gone")}</Empty>;
  const { item, shares, candidates, used_by: uses, history } = detail.data;
  const owner = !item.shared_with_me;
  // Read from a connected password manager (ADR-0048): changed there, not here.
  const linked = item.source_id != null;
  // A virtual card (ADR-0079) is made and closed by Bragnan: closed from Payments, never edited.
  const virtual = item.kind === "card" && item.tags.includes(VIRTUAL_CARD_TAG);
  // Those of its kind, then those the person named, before the notes that end every item.
  const own = item.managed
    ? []
    : (kindFields[item.kind as VaultKind] ?? []).map((f) => ({ ...f, label: t(`fields.${f.key}`) }));
  const added = (item.extra ?? []).map((f) => ({ key: `extra.${f.id}`, label: f.label, multiline: false }));
  const last = own.at(-1)?.key === "notes" ? own.length - 1 : own.length;
  const fields = [...own.slice(0, last), ...added, ...own.slice(last)];

  const copy = (key: string) =>
    reveal.mutate(
      { id, purpose: "copy" },
      {
        onSuccess: async (r) => {
          const value = valuesOf(r)[key];
          if (typeof value !== "string") return notify.warn(t("empty"));
          await toClipboard(value);
        },
        onError: notify.error,
      },
    );

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="words">
          <h3 className="m-0 break-words text-[15px] font-semibold">{item.name}</h3>
          <p className="m-0 mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
            <span>{t(`kinds.${item.managed ? "managed" : item.kind}`)}</span>
            {item.shared_with_me && <span>· {t("sharedBy", { name: item.owner_name ?? "?" })}</span>}
            {linked && <span>· {t("sources.from", { name: item.source_name ?? "?" })}</span>}
            {virtual && <span>· {t("issuers.virtualItem")}</span>}
            {item.last_used_at && <span>· {t("lastUsed", { when: ago(item.last_used_at) })}</span>}
          </p>
          {item.url && (
            <a
              href={item.url}
              target="_blank"
              rel="noopener noreferrer"
              className="mt-1 inline-flex items-center gap-1 text-xs text-accent"
            >
              {item.url}
              <IconExternalLink size={12} aria-hidden="true" />
            </a>
          )}
          {item.tags.length > 0 && (
            <div className="mt-2 flex flex-wrap gap-1">
              {item.tags.map((tag) => (
                <WordBadge key={tag} size="xs" variant="light">
                  {tag}
                </WordBadge>
              ))}
            </div>
          )}
        </div>
        {owner && !item.managed && !linked && !virtual && (
          <div className="flex flex-wrap gap-2">
            <DisabledReason info={tips("vaultDuplicate")} reason={item.expired ? t("expired") : null}>
              <Button
                size="xs"
                variant="default"
                disabled={item.expired}
                leftSection={<IconCopyPlus size={14} aria-hidden="true" />}
                onClick={onDuplicate}
              >
                {t("duplicate")}
              </Button>
            </DisabledReason>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconPencil size={14} aria-hidden="true" />}
              onClick={onEdit}
            >
              {t("edit")}
            </Button>
            <Button
              size="xs"
              variant="light"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              loading={remove.isPending}
              onClick={async () => {
                if (
                  await confirmAction({
                    message: t("confirmDelete", { name: item.name }),
                    confirmLabel: t("delete"),
                  })
                )
                  remove.mutate(id, { onSuccess: onDeleted, onError: notify.error });
              }}
            >
              {t("delete")}
            </Button>
          </div>
        )}
      </div>

      {item.pending && owner && (
        <div className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2">
          <p className="m-0 text-xs" style={{ color: "var(--warn)" }}>
            {t("pending")}
          </p>
          <Explained info={tips("vaultKeep")}>
            <Button
              size="xs"
              variant="default"
              className="self-start"
              loading={keep.isPending}
              onClick={() => keep.mutate({ id, body: {} }, { onError: notify.error })}
            >
              {t("keep")}
            </Button>
          </Explained>
        </div>
      )}
      {item.expired && (
        <p className="m-0 rounded-xl border border-line px-3 py-2 text-xs" style={{ color: "var(--danger)" }}>
          {t("expired")}
        </p>
      )}
      {!item.expired && item.rotation_due && item.rotate_after && (
        <p className="m-0 rounded-xl border border-line px-3 py-2 text-xs" style={{ color: "var(--warn)" }}>
          {t("rotate", { date: format.dateTime(new Date(item.rotate_after), { dateStyle: "medium" }) })}
        </p>
      )}

      {item.managed ? (
        <Empty>{t("managedHelp")}</Empty>
      ) : (
        <Card
          id="vault-fields"
          title={t("contents")}
          actions={
            !item.expired && (
              <Button
                size="xs"
                variant="default"
                leftSection={
                  shown ? (
                    <IconEyeOff size={14} aria-hidden="true" />
                  ) : (
                    <IconEye size={14} aria-hidden="true" />
                  )
                }
                loading={reveal.isPending && !shown}
                onClick={() =>
                  shown
                    ? setShown(null)
                    : reveal.mutate(
                        { id, purpose: "reveal" },
                        { onSuccess: (r) => setShown(valuesOf(r)), onError: notify.error },
                      )
                }
              >
                {shown ? t("hide") : t("show")}
              </Button>
            )
          }
        >
          <dl className="m-0 flex flex-col gap-3">
            {fields.map((f) => {
              const value = shown?.[f.key];
              return (
                <div key={f.key} className="grid grid-cols-[110px_1fr] items-start gap-3">
                  <dt className="break-words pt-1 text-xs text-muted">{f.label}</dt>
                  <dd className="m-0 flex min-w-0 items-start justify-between gap-3">
                    <span
                      className={`min-w-0 break-words whitespace-pre-wrap pt-1 text-sm ${f.multiline ? "" : "font-mono"}`}
                      data-testid={`vault-field-${f.key}`}
                    >
                      {shown ? (typeof value === "string" ? value : "—") : "••••••••"}
                    </span>
                    {!f.multiline && !item.expired && (
                      <Tooltip label={t("copy")}>
                        <ActionIcon
                          variant="subtle"
                          size="sm"
                          aria-label={t("copyField", { field: f.label })}
                          onClick={() => copy(f.key)}
                        >
                          <IconCopy size={14} aria-hidden="true" />
                        </ActionIcon>
                      </Tooltip>
                    )}
                  </dd>
                </div>
              );
            })}
            {item.has_totp && !item.expired && <OneTimeCode id={id} />}
          </dl>
          {shown && <p className="m-0 text-xs text-muted">{t("hidesSoon")}</p>}
        </Card>
      )}

      {linked && <p className="m-0 text-xs text-muted">{t("sources.readOnly")}</p>}
      {owner && !item.managed && !linked && !virtual && (
        <Shares id={id} shares={shares} candidates={candidates} />
      )}
      {uses.length > 0 && <UsedBy uses={uses} />}

      <Card
        id="vault-history"
        title={t("history.title")}
        intro={owner ? t("history.intro") : t("history.mine")}
      >
        {history.length === 0 ? (
          <Empty>{t("history.empty")}</Empty>
        ) : (
          <ol className="m-0 flex list-none flex-col gap-2 p-0 text-xs">
            {history.map((h, i) => (
              <li key={i} className="flex flex-wrap justify-between gap-2">
                <span>
                  {t(`history.actions.${h.action.replace("vault.", "")}`)}
                  {h.reason?.startsWith("user.")
                    ? ` · ${t(`history.reasons.${h.reason.slice(5)}`)}`
                    : h.reason?.startsWith("broker:")
                      ? ` · ${t("history.reasons.broker", { tool: h.reason.slice(7) })}`
                      : h.reason
                        ? ` · ${h.reason}`
                        : ""}
                  {h.actor_type === "agent"
                    ? ` · ${t("history.agent", { name: h.actor_name ?? "?" })}`
                    : h.actor_name
                      ? ` · ${h.actor_name}`
                      : ""}
                </span>
                <time className="text-muted" dateTime={h.created_at}>
                  {format.dateTime(new Date(h.created_at), { dateStyle: "medium", timeStyle: "short" })}
                </time>
              </li>
            ))}
          </ol>
        )}
      </Card>
    </div>
  );
}

function OneTimeCode({ id }: { id: string }) {
  const t = useTranslations("vault");
  const notify = useNotify();
  const code = useVaultCode();
  const toClipboard = useCopy();
  const [state, setState] = useState<{ code: string; until: number; period: number } | null>(null);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!state) return;
    const timer = setInterval(() => {
      const n = Date.now();
      setNow(n);
      if (n >= state.until) setState(null);
    }, 500);
    return () => clearInterval(timer);
  }, [state]);

  const left = state ? Math.max(0, Math.ceil((state.until - now) / 1000)) : 0;
  return (
    <div className="grid grid-cols-[110px_1fr] items-center gap-3">
      <dt className="text-xs text-muted">{t("fields.code")}</dt>
      <dd className="m-0 flex items-center gap-3">
        {state ? (
          <>
            <span className="font-mono text-lg tracking-[0.2em]" data-testid="vault-code">
              {state.code}
            </span>
            <RingProgress
              size={28}
              thickness={3}
              sections={[{ value: (left / state.period) * 100, color: "var(--accent)" }]}
              aria-label={t("codeLeft", { seconds: left })}
            />
          </>
        ) : (
          <Button
            size="xs"
            variant="default"
            loading={code.isPending}
            onClick={() =>
              code.mutate(id, {
                onSuccess: (c) => {
                  setNow(Date.now());
                  setState({ code: c.code, until: Date.now() + c.remaining * 1000, period: c.period });
                },
                onError: notify.error,
              })
            }
          >
            {t("showCode")}
          </Button>
        )}
        {state && (
          <Tooltip label={t("copy")}>
            <ActionIcon
              variant="subtle"
              size="sm"
              className="ms-auto"
              aria-label={t("copyField", { field: t("fields.code") })}
              onClick={() => void toClipboard(state.code)}
            >
              <IconCopy size={14} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
      </dd>
    </div>
  );
}

type Use = NonNullable<ReturnType<typeof useVaultItem>["data"]>["used_by"][number];

/** What signs in with this item: what a new value reaches, and what stops without it. */
function UsedBy({ uses }: { uses: Use[] }) {
  const t = useTranslations("vault.usedBy");
  const openSettings = useUi((s) => s.openSettings);
  const openAutomation = useUi((s) => s.openAutomation);
  const go = useUi((s) => s.go);
  const places: Record<string, { icon: Icon; open: (id: string) => void }> = {
    api: { icon: IconApi, open: () => openSettings("apis") },
    automation: { icon: IconRobot, open: openAutomation },
    source: { icon: IconPlugConnected, open: () => go({ panel: "vault", view: "sources" }) },
    cards: { icon: IconCreditCard, open: () => go({ panel: "vault", view: "payments" }) },
  };
  return (
    <Card id="vault-used-by" title={t("title")} intro={t("intro")}>
      <ul className="m-0 flex list-none flex-col gap-1 p-0">
        {uses.map((u) => {
          const place = places[u.kind];
          if (!place) return null;
          const { icon: PlaceIcon, open } = place;
          return (
            <li key={`${u.kind}-${u.id}`}>
              <Button
                fullWidth
                size="sm"
                variant="subtle"
                color="gray"
                justify="flex-start"
                leftSection={<PlaceIcon size={16} className="text-accent" aria-hidden="true" />}
                rightSection={<IconChevronRight size={14} aria-hidden="true" />}
                styles={{ label: { flex: 1 } }}
                onClick={() => open(u.id)}
              >
                <span className="min-w-0 flex-1 truncate text-start leading-normal">{u.name}</span>
                <span className="ms-2 shrink-0 text-xs font-normal text-muted">{t(`kinds.${u.kind}`)}</span>
              </Button>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}

function Shares({
  id,
  shares,
  candidates,
}: {
  id: string;
  shares: { user_id: string; display_name: string; avatar?: AvatarLook }[];
  candidates: { user_id: string; display_name: string }[];
}) {
  const t = useTranslations("vault");
  const notify = useNotify();
  const sure = useSure();
  const unshare = useUnshareVaultItem();
  const [sharing, setSharing] = useState(false);
  const nobody =
    candidates.length > 0 ? null : shares.length > 0 ? t("sharing.everyone") : t("sharing.nobody");

  return (
    <Card
      id="vault-shares"
      title={t("sharing.title")}
      intro={t("sharing.intro")}
      actions={
        <DisabledReason reason={nobody}>
          <Button
            size="xs"
            disabled={nobody !== null}
            leftSection={<IconUserPlus size={14} aria-hidden="true" />}
            onClick={() => setSharing(true)}
          >
            {t("sharing.share")}
          </Button>
        </DisabledReason>
      }
    >
      {shares.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {shares.map((s) => (
            <li key={s.user_id} className="flex items-center justify-between gap-2 text-sm">
              <span className="flex min-w-0 items-center gap-2">
                <Avatar name={s.display_name} avatar={s.avatar} size={24} />
                <span className="truncate">{s.display_name}</span>
              </span>
              <Button
                size="xs"
                variant="subtle"
                color="red"
                onClick={() =>
                  void sure("secretShare", { name: s.display_name }, () =>
                    unshare.mutate({ id, user_id: s.user_id }, { onError: notify.error }),
                  )
                }
              >
                {t("sharing.revoke")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {nobody && <Empty>{nobody}</Empty>}
      <FormModal opened={sharing} onClose={() => setSharing(false)} title={t("sharing.with")} size="md">
        <ShareForm id={id} candidates={candidates} onDone={() => setSharing(false)} />
      </FormModal>
    </Card>
  );
}

function ShareForm({
  id,
  candidates,
  onDone,
}: {
  id: string;
  candidates: { user_id: string; display_name: string }[];
  onDone: () => void;
}) {
  const t = useTranslations("vault");
  const notify = useNotify();
  const share = useShareVaultItem();
  const [who, setWho] = useState<string | null>(null);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("sharing.with")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!who) return;
        share.mutate(
          { id, user_id: who },
          {
            onSuccess: () => {
              notify.saved();
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <Select
        label={t("sharing.with")}
        data={candidates.map((c) => ({ value: c.user_id, label: c.display_name }))}
        value={who}
        onChange={setWho}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!who} reason={t("sharing.needs")} loading={share.isPending}>
          {t("sharing.share")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
