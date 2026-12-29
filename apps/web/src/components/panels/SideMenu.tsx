"use client";

import { Tabs, UnstyledButton } from "@mantine/core";
import { useMergedRef } from "@mantine/hooks";
import { IconArrowLeft, IconChevronRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { Fragment, useEffect, useRef, useState } from "react";
import { useFades } from "@/lib/fades";
import { faceOf, type MenuEntry } from "@/lib/menuPages";
import type { SectionsPanelId } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";

/**
 * The menu of My Bragnan or of Administration beside what it opens (ADR-0238). While what is open is one of several
 * pages of an entry, the menu is these pages, with the way back to the whole menu above them.
 */
export function SideMenu({
  panel,
  menu,
  section,
  children,
}: {
  panel: SectionsPanelId;
  menu: MenuEntry[];
  section: string;
  children: React.ReactNode;
}) {
  const t = useTranslations("settings");
  const space = useTranslations("menu.items")(`${panel}.label`);
  const go = useUi((s) => s.go);
  const entry = menu.find((e) => e.tabs.some((tab) => tab.id === section));
  // The entry whose pages were left for the whole menu: opening another one, or it again, shows pages again.
  const [left, setLeft] = useState<string | null>(null);
  const inside = entry && entry.tabs.length > 1 && left !== entry.id ? entry : null;
  const fades = useFades<HTMLDivElement>();
  const list = useRef<HTMLDivElement>(null);
  const listRef = useMergedRef(list, fades);
  // What was pressed is gone when the menu changes: the keyboard goes on from what is open.
  const pressed = useRef(false);
  const level = inside?.id;
  useEffect(() => {
    const open = list.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
    // Also in sight after a reload or from a link.
    open?.scrollIntoView({ block: "nearest", inline: "nearest" });
    if (pressed.current) open?.focus({ preventScroll: true });
    pressed.current = false;
  }, [section, level]);
  const whole = () => {
    pressed.current = true;
    setLeft(entry?.id ?? null);
  };
  const open = (id: string) => {
    const into = menu.find((e) => e.tabs.some((tab) => tab.id === id));
    // Another menu takes the place of this one: into the pages of an entry.
    pressed.current = !inside && !!into && into.tabs.length > 1;
    setLeft(null);
    go({ panel, section: id });
  };
  return (
    <Tabs
      className="panel-columns"
      value={section}
      onChange={(id) => id && open(id)}
      // With the arrows, going past an entry of the whole menu does not enter its pages: Enter does.
      activateTabWithKeyboard={!!inside}
      variant="pills"
      radius="md"
      orientation="vertical"
      classNames={{ panel: "panel-column min-w-0 ps-5" }}
      styles={{
        // Names may take two lines: in some languages they are twice as long as in English.
        tabLabel: { textAlign: "start", overflowWrap: "break-word", minWidth: 0, flex: 1 },
        tab: { padding: "7px 12px", fontSize: 13, whiteSpace: "normal", lineHeight: 1.3 },
        list: { gap: 2 },
      }}
    >
      <div
        ref={listRef}
        className="panel-sections fades flex w-[220px] shrink-0 flex-col border-e border-line pe-4"
      >
        {inside && (
          <>
            <UnstyledButton className="menu-back" onClick={whole}>
              <IconArrowLeft size={16} className="shrink-0 rtl:-scale-x-100" aria-hidden="true" />
              {space}
            </UnstyledButton>
            <span className="px-3 pb-1 pt-3 text-[13px] font-semibold">{t(faceOf(inside).label)}</span>
          </>
        )}
        <Tabs.List
          key={level ?? "all"}
          aria-label={inside ? t(faceOf(inside).label) : t(`sectionsOf.${panel}`)}
        >
          {inside
            ? inside.tabs.map(({ id, icon: Icon }) => (
                <Tabs.Tab
                  key={id}
                  value={id}
                  data-guide={`section.${id}`}
                  leftSection={<Icon size={16} aria-hidden="true" />}
                >
                  {t(`tabs.${id}`)}
                </Tabs.Tab>
              ))
            : menu.map((e, i) => {
                const { icon: Icon, label } = faceOf(e);
                const value = e === entry ? section : e.tabs[0]!.id;
                return (
                  <Fragment key={e.id}>
                    {e.group !== menu[i - 1]?.group && (
                      <span
                        aria-hidden="true"
                        className="px-3 pb-1 pt-3 text-[11px] font-medium text-muted first:pt-0"
                      >
                        {t(`groups.${e.group}`)}
                      </span>
                    )}
                    <Tabs.Tab
                      value={value}
                      data-guide={`section.${value}`}
                      data-page={e.id}
                      leftSection={<Icon size={16} aria-hidden="true" />}
                      rightSection={
                        e.tabs.length > 1 && (
                          <IconChevronRight
                            size={14}
                            className="opacity-60 rtl:-scale-x-100"
                            aria-hidden="true"
                          />
                        )
                      }
                    >
                      {t(label)}
                    </Tabs.Tab>
                  </Fragment>
                );
              })}
        </Tabs.List>
      </div>
      {/* One panel for what is open: a section loads (and refreshes) when it is shown. */}
      <Tabs.Panel key={section} value={section}>
        {entry && entry.tabs.length > 1 && (
          <nav aria-label={t("sections.trail")} className="mb-3 text-[13px] text-muted">
            <ol className="m-0 flex list-none flex-wrap items-center gap-1 p-0">
              <li>
                <UnstyledButton className="trail-step" onClick={whole}>
                  {space}
                </UnstyledButton>
              </li>
              <Step>
                {section === entry.tabs[0]!.id ? (
                  <span>{t(faceOf(entry).label)}</span>
                ) : (
                  <UnstyledButton className="trail-step" onClick={() => open(entry.tabs[0]!.id)}>
                    {t(faceOf(entry).label)}
                  </UnstyledButton>
                )}
              </Step>
              <Step>
                <span aria-current="page" className="text-ink">
                  {t(`tabs.${section}`)}
                </span>
              </Step>
            </ol>
          </nav>
        )}
        {children}
      </Tabs.Panel>
    </Tabs>
  );
}

function Step({ children }: { children: React.ReactNode }) {
  return (
    <li className="flex items-center gap-1">
      <IconChevronRight size={13} className="shrink-0 rtl:-scale-x-100" aria-hidden="true" />
      {children}
    </li>
  );
}
