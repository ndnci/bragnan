"use client";

import { ActionIcon, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import { IconArrowLeft, IconChevronDown, IconChevronRight, IconList, IconSearch } from "@tabler/icons-react";
import { useMessages, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { faceOf, type MenuEntry, pageOf } from "@/lib/menuPages";
import { cameFromList, openFromList, toList } from "@/lib/sections";
import { matchesSearch, messageStrings } from "@/lib/search";
import type { SectionsPanelId, SettingsTab } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";
import { Empty } from "./ui";

/**
 * The menu of My Bragnan or Administration on a phone: its entries, by group. One with several pages unfolds in
 * place (ADR-0238). The search also finds what is inside the pages, and gives the pages themselves. A press opens one,
 * which then has the whole window (`SectionTitle`).
 */
export function SectionsList({
  panel,
  menu,
  last,
}: {
  panel: SectionsPanelId;
  menu: MenuEntry[];
  /** The section that was open before the list, if one was: the keyboard goes on from there. */
  last?: string;
}) {
  const t = useTranslations("settings");
  const messages = useMessages();
  const [query, setQuery] = useState("");
  // The entry of what was open is unfolded: going back shows where one was.
  const [open, setOpen] = useState<string | null>(
    () => menu.find((e) => e.tabs.some((tab) => tab.id === last))?.id ?? null,
  );
  const list = useRef<HTMLElement>(null);
  useEffect(() => {
    // A window that opens has the focus on its close button: it is left there.
    const lost = document.activeElement === document.body;
    if (lost && last) list.current?.querySelector<HTMLElement>(`[data-section="${last}"]`)?.focus();
  }, [last]);
  const looking = !!query.trim();
  const found = menu
    .map((e) => ({
      ...e,
      tabs: looking
        ? e.tabs.filter(({ id, search }) =>
            matchesSearch(
              query,
              t(`tabs.${id}`),
              t(faceOf(e).label),
              t(`groups.${e.group}`),
              messageStrings(messages, search),
            ),
          )
        : e.tabs,
    }))
    .filter((e) => e.tabs.length > 0);
  const groups = [...new Set(found.map((e) => e.group))];
  const row = ({ id, icon: Icon }: SettingsTab, within = false) => (
    <UnstyledButton
      className={`section-row ${within ? "ps-11" : ""}`}
      data-guide={`section.${id}`}
      data-section={id}
      onClick={() => openFromList(panel, id)}
    >
      <Icon size={within ? 17 : 19} stroke={1.6} className="shrink-0 text-accent" aria-hidden="true" />
      <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{t(`tabs.${id}`)}</span>
      <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
    </UnstyledButton>
  );
  return (
    <nav ref={list} aria-label={t(`sectionsOf.${panel}`)} className="flex flex-col gap-4">
      <TextInput
        type="search"
        aria-label={t("sections.search")}
        placeholder={t("sections.search")}
        leftSection={<IconSearch size={16} aria-hidden="true" />}
        value={query}
        onChange={(e) => setQuery(e.currentTarget.value)}
      />
      {groups.length === 0 && <Empty>{t("sections.none")}</Empty>}
      {groups.map((group) => (
        <section key={group} aria-labelledby={`sections-${group}`}>
          <h3 id={`sections-${group}`} className="m-0 px-1 pb-1.5 text-xs font-medium text-muted">
            {t(`groups.${group}`)}
          </h3>
          <ul className="m-0 list-none overflow-hidden rounded-2xl border border-line bg-surface p-0">
            {found
              .filter((e) => e.group === group)
              .flatMap((e) =>
                // What was looked for is given itself, not the entry it is in.
                looking || e.tabs.length === 1
                  ? e.tabs.map((tab) => (
                      <li key={tab.id} className="border-t border-line first:border-t-0">
                        {row(tab)}
                      </li>
                    ))
                  : [
                      <li key={e.id} className="border-t border-line first:border-t-0">
                        <Entry
                          entry={e}
                          open={open === e.id}
                          onToggle={() => setOpen(open === e.id ? null : e.id)}
                        />
                        {open === e.id && (
                          <ul className="m-0 list-none p-0 pb-1.5" id={`pages-${e.id}`}>
                            {e.tabs.map((tab) => (
                              <li key={tab.id}>{row(tab, true)}</li>
                            ))}
                          </ul>
                        )}
                      </li>,
                    ],
              )}
          </ul>
        </section>
      ))}
    </nav>
  );
}

function Entry({ entry, open, onToggle }: { entry: MenuEntry; open: boolean; onToggle: () => void }) {
  const t = useTranslations("settings");
  const { icon: Icon, label } = faceOf(entry);
  return (
    <UnstyledButton
      className="section-row"
      data-page={entry.id}
      aria-expanded={open}
      aria-controls={open ? `pages-${entry.id}` : undefined}
      onClick={onToggle}
    >
      <Icon size={19} stroke={1.6} className="shrink-0 text-accent" aria-hidden="true" />
      <span className="flex min-w-0 flex-1 flex-col [overflow-wrap:anywhere]">
        {t(label)}
        {!open && (
          <span className="truncate text-xs text-muted">
            {entry.tabs.map((tab) => t(`tabs.${tab.id}`)).join(" · ")}
          </span>
        )}
      </span>
      <IconChevronDown
        size={16}
        className={`shrink-0 text-muted transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`}
        aria-hidden="true"
      />
    </UnstyledButton>
  );
}

/**
 * The head of the window while a section is open on a phone: the way back, and the name of the section.
 * `back` is the screen a button brought here from: the arrow goes there, and the list has a button of its own.
 */
export function SectionTitle({
  panel,
  section,
  back,
}: {
  panel: SectionsPanelId;
  section: string;
  back: React.ReactNode;
}) {
  const t = useTranslations();
  const all = t("settings.sections.all");
  const title = useRef<HTMLSpanElement>(null);
  const page = pageOf(section);
  // The row that was pressed is gone: the reader goes on with the name of what it opened.
  useEffect(() => {
    if (cameFromList(useUi.getState().route)) title.current?.focus({ preventScroll: true });
  }, [section]);
  const list = (icon: React.ReactNode) => (
    <Tooltip label={all}>
      <ActionIcon
        variant="subtle"
        color="gray"
        size="lg"
        aria-label={all}
        onClick={() => toList(panel, section)}
      >
        {icon}
      </ActionIcon>
    </Tooltip>
  );
  return (
    <div className="flex items-center gap-2">
      {back || list(<IconArrowLeft size={20} stroke={1.7} aria-hidden="true" />)}
      <span
        ref={title}
        tabIndex={-1}
        className="flex min-w-0 flex-1 flex-col gap-0.5 outline-none"
        data-guide={`section.${section}`}
      >
        <span className="text-[17px] font-semibold leading-tight">{t(`settings.tabs.${section}`)}</span>
        <span className="text-xs text-muted">
          {t(`menu.items.${panel}.label`)}
          {page && page.sections.length > 1 && ` › ${t(`settings.pages.${page.id}`)}`}
        </span>
      </span>
      {back && list(<IconList size={20} stroke={1.7} aria-hidden="true" />)}
    </div>
  );
}
