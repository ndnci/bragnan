"use client";

import { ActionIcon, Button, Loader, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconArrowsTransferDown,
  IconLayoutGrid,
  IconPlugConnected,
  IconPlus,
  IconReceipt,
  IconSearch,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { useVaultItems, useVaultItem, type VaultItem } from "@/lib/api";
import { usePanelPage, useScrollMemory } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { pathOf } from "@/lib/routes";
import { InfoBadge } from "../Explain";
import { Empty, PanelSkeleton, ListSkeleton } from "./ui";
import { ItemDetail } from "./vault/ItemDetail";
import { ItemEditor } from "./vault/ItemEditor";
import { Purchases } from "./vault/Purchases";
import { Sources } from "./vault/Sources";
import { Transfer } from "./vault/Transfer";
import { cardLabel, hostOf, KindIcon, vaultKinds } from "./vault/kinds";

type Mode =
  | { view: "none" }
  | { view: "item"; id: string }
  | { view: "new" }
  | { view: "edit"; id: string }
  | { view: "copy"; id: string }
  | { view: "transfer" }
  | { view: "sources" }
  | { view: "payments" };

/** Vault (W-009): logins, API keys, secure notes, one-time codes and payment cards, encrypted at
 * rest; purchase rules and the record of purchases (ADR-0054). */
export default function VaultPanel() {
  const t = useTranslations("vault");
  const narrow = useMediaQuery("(max-width: 720px)");
  const [kind, setKind] = useState("all");
  const [q, setQ] = useState("");
  const [debounced] = useDebouncedValue(q.trim(), 250);
  // What is open is in the address; a form is not: it has nothing to come back to.
  const at = usePanelRoute("vault");
  const go = useUi((s) => s.go);
  const [form, setForm] = useState<"new" | "edit" | "copy" | null>(null);
  const here = pathOf(at);
  const [formAt, setFormAt] = useState(here);
  if (formAt !== here) {
    setFormAt(here);
    setForm(null);
  }
  const mode: Mode =
    form === "new"
      ? { view: "new" }
      : at.item
        ? { view: form ?? "item", id: at.item }
        : { view: at.view ?? "none" };
  const setMode = (to: Mode) => {
    setForm(to.view === "new" || to.view === "edit" || to.view === "copy" ? to.view : null);
    if (to.view === "new") return;
    if ("id" in to) go({ panel: "vault", item: to.id });
    else go({ panel: "vault", view: to.view === "none" ? undefined : to.view });
  };
  usePanelPage(1, "id" in mode ? `${mode.view}/${mode.id}` : mode.view);
  const listBox = useScrollMemory<HTMLUListElement>(`vault/items/${kind}`);
  const items = useVaultItems({ kind: kind === "all" ? undefined : kind, q: debounced || undefined });
  const list = items.data ?? [];
  const selected = "id" in mode ? mode.id : null;

  const showList = !narrow || mode.view === "none";
  const showDetail = !narrow || mode.view !== "none";

  return (
    <div className="flex flex-col gap-4">
      <div className="flex min-h-[520px] gap-5">
        {showList && (
          <div className={`flex min-w-0 flex-col gap-3 ${narrow ? "flex-1" : "w-[300px] shrink-0"}`}>
            <div className="flex items-end gap-2">
              <TextInput
                className="min-w-0 flex-1"
                size="xs"
                label={t("search")}
                leftSection={<IconSearch size={14} aria-hidden="true" />}
                value={q}
                onChange={(e) => setQ(e.currentTarget.value)}
              />
              <Button
                data-guide="vault.add"
                size="xs"
                leftSection={<IconPlus size={14} aria-hidden="true" />}
                onClick={() => setMode({ view: "new" })}
              >
                {t("new")}
              </Button>
              {/* Views of the vault: a group the screenshot tour walks through (data-views). */}
              <div className="flex items-center gap-2" data-views>
                <Tooltip label={t("transfer.open")}>
                  <ActionIcon
                    size="md"
                    variant="default"
                    aria-label={t("transfer.open")}
                    aria-pressed={mode.view === "transfer"}
                    onClick={() => setMode({ view: "transfer" })}
                  >
                    <IconArrowsTransferDown size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
                <Tooltip label={t("purchases.open")}>
                  <ActionIcon
                    size="md"
                    variant="default"
                    aria-label={t("purchases.open")}
                    aria-pressed={mode.view === "payments"}
                    onClick={() => setMode({ view: "payments" })}
                  >
                    <IconReceipt size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
                <Tooltip label={t("sources.open")}>
                  <ActionIcon
                    size="md"
                    variant="default"
                    aria-label={t("sources.open")}
                    aria-pressed={mode.view === "sources"}
                    onClick={() => setMode({ view: "sources" })}
                  >
                    <IconPlugConnected size={16} aria-hidden="true" />
                  </ActionIcon>
                </Tooltip>
              </div>
            </div>
            {/* One line in every language: an icon each, and the name of the one chosen. */}
            <SegmentedControl
              size="xs"
              value={kind}
              onChange={setKind}
              aria-label={t("filter")}
              data-testid="vault-kinds"
              styles={{
                root: { flexWrap: "nowrap" },
                control: { flex: "1 0 auto" },
                label: { paddingInline: 8 },
              }}
              data={["all", ...vaultKinds].map((k) => {
                const name = t(`filters.${k}`);
                return {
                  value: k,
                  label: (
                    <Tooltip label={name} disabled={k === kind}>
                      <span className="flex items-center gap-1.5">
                        {k === "all" ? (
                          <IconLayoutGrid size={15} stroke={1.6} aria-hidden="true" />
                        ) : (
                          <KindIcon kind={k} size={15} />
                        )}
                        <span className={k === kind ? "whitespace-nowrap" : "sr-only"}>{name}</span>
                      </span>
                    </Tooltip>
                  ),
                };
              })}
            />
            {items.isLoading ? (
              <ListSkeleton />
            ) : list.length === 0 ? (
              <Empty>{debounced || kind !== "all" ? t("noMatch") : t("emptyList")}</Empty>
            ) : (
              <ul
                ref={listBox}
                className="m-0 flex max-h-[560px] list-none flex-col gap-2 overflow-y-auto p-0"
                aria-label={t("items")}
              >
                {list.map((item) => (
                  <li key={item.id}>
                    <Row
                      item={item}
                      active={item.id === selected}
                      onOpen={() => setMode({ view: "item", id: item.id })}
                    />
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
        {showDetail && (
          <div className={`flex min-w-0 flex-1 flex-col gap-4 ${narrow ? "" : "border-s border-line ps-5"}`}>
            {narrow && (
              <Button
                size="xs"
                variant="subtle"
                className="self-start"
                leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
                onClick={() => setMode({ view: "none" })}
              >
                {t("back")}
              </Button>
            )}
            {mode.view === "none" && <Empty>{t("pick")}</Empty>}
            {mode.view === "item" && (
              <ItemDetail
                key={mode.id}
                id={mode.id}
                onEdit={() => setMode({ view: "edit", id: mode.id })}
                onDuplicate={() => setMode({ view: "copy", id: mode.id })}
                onDeleted={() => setMode({ view: "none" })}
              />
            )}
            {mode.view === "new" && (
              <ItemEditor
                onDone={(id) => setMode({ view: "item", id })}
                onCancel={() => setMode({ view: "none" })}
              />
            )}
            {mode.view === "transfer" && <Transfer onDone={() => setMode({ view: "none" })} />}
            {mode.view === "sources" && <Sources onImported={() => setMode({ view: "none" })} />}
            {mode.view === "payments" && <Purchases />}
            {(mode.view === "edit" || mode.view === "copy") && (
              <EditLoader
                key={mode.view}
                id={mode.id}
                copy={mode.view === "copy"}
                onDone={(id) => setMode({ view: "item", id })}
              />
            )}
          </div>
        )}
      </div>
      <p className="m-0 text-xs text-muted">{t("notice")}</p>
    </div>
  );
}

function EditLoader({ id, copy, onDone }: { id: string; copy: boolean; onDone: (id: string) => void }) {
  const detail = useVaultItem(id);
  if (!detail.data) return <PanelSkeleton />;
  return (
    <ItemEditor key={id} item={detail.data.item} copy={copy} onDone={onDone} onCancel={() => onDone(id)} />
  );
}

function Row({ item, active, onOpen }: { item: VaultItem; active: boolean; onOpen: () => void }) {
  const t = useTranslations("vault");
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-current={active ? "true" : undefined}
      className="flex w-full items-center gap-3 rounded-xl border border-line bg-bg px-3 py-2 text-start hover:bg-surface aria-[current=true]:border-accent aria-[current=true]:bg-surface"
    >
      <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-line text-accent">
        <KindIcon kind={item.managed ? "managed" : item.kind} network={item.card?.brand} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="truncate text-sm text-ink">{item.name}</span>
        <span className="truncate text-xs text-muted">
          {hostOf(item.url) ??
            cardLabel(item.card, t(`brands.${item.card?.brand ?? "card"}`)) ??
            t(`kinds.${item.managed ? "managed" : item.kind}`)}
        </span>
      </span>
      <span className="flex shrink-0 flex-col items-end gap-1">
        {item.expired ? (
          <InfoBadge info={t("badgesInfo.expired")} size="xs" color="red" variant="light">
            {t("badges.expired")}
          </InfoBadge>
        ) : (
          item.rotation_due && (
            <InfoBadge info={t("badgesInfo.rotate")} size="xs" color="yellow" variant="light">
              {t("badges.rotate")}
            </InfoBadge>
          )
        )}
        {item.pending && (
          <InfoBadge info={t("badgesInfo.pending")} size="xs" color="yellow" variant="light">
            {t("badges.pending")}
          </InfoBadge>
        )}
        {item.source_name && (
          <InfoBadge
            info={t("badgesInfo.source", { name: item.source_name })}
            size="xs"
            variant="outline"
            className="max-w-[110px]"
          >
            {item.source_name}
          </InfoBadge>
        )}
        {(item.shared_with_me || item.shares > 0) && (
          <InfoBadge
            info={item.shared_with_me ? t("badgesInfo.sharedWithMe") : t("badgesInfo.shared")}
            size="xs"
            variant="light"
          >
            {item.shared_with_me ? t("badges.sharedWithMe") : t("badges.shared")}
          </InfoBadge>
        )}
      </span>
    </button>
  );
}
