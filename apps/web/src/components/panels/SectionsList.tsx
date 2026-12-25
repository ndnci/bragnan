"use client";

import { ActionIcon, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import { IconArrowLeft, IconChevronRight, IconList, IconSearch } from "@tabler/icons-react";
import { useMessages, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { cameFromList, openFromList, toList } from "@/lib/sections";
import { matchesSearch, messageStrings } from "@/lib/search";
import type { SectionsPanelId, SettingsTab } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";
import { Empty } from "./ui";

/**
 * The sections of My Bragnan or Administration on a phone: all of them, by group, with a search that also
 * finds what is inside them. A press opens one, which then has the whole window (`SectionTitle`).
 */
export function SectionsList({
  panel,
  tabs,
  last,
}: {
  panel: SectionsPanelId;
  tabs: SettingsTab[];
  /** The section that was open before the list: the keyboard goes on from there. */
  last: string;
}) {
  const t = useTranslations("settings");
  const messages = useMessages();
  const [query, setQuery] = useState("");
  const list = useRef<HTMLElement>(null);
  useEffect(() => {
    // A window that opens has the focus on its close button: it is left there.
    const lost = document.activeElement === document.body;
    if (lost) list.current?.querySelector<HTMLElement>(`[data-section="${last}"]`)?.focus();
  }, [last]);
  const found = tabs.filter(
    ({ id, group, search }) =>
      !query.trim() ||
      matchesSearch(query, t(`tabs.${id}`), t(`groups.${group}`), messageStrings(messages, search)),
  );
  const groups = [...new Set(found.map((tab) => tab.group))];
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
              .filter((tab) => tab.group === group)
              .map(({ id, icon: Icon }) => (
                <li key={id} className="border-t border-line first:border-t-0">
                  <UnstyledButton
                    className="section-row"
                    data-guide={`section.${id}`}
                    data-section={id}
                    onClick={() => openFromList(panel, id)}
                  >
                    <Icon size={19} stroke={1.6} className="shrink-0 text-accent" aria-hidden="true" />
                    <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{t(`tabs.${id}`)}</span>
                    <IconChevronRight
                      size={16}
                      className="shrink-0 text-muted"
                      aria-hidden="true"
                    />
                  </UnstyledButton>
                </li>
              ))}
          </ul>
        </section>
      ))}
    </nav>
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
        <span className="text-xs text-muted">{t(`menu.items.${panel}.label`)}</span>
      </span>
      {back && list(<IconList size={20} stroke={1.7} aria-hidden="true" />)}
    </div>
  );
}
