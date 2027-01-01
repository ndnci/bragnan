"use client";

import { Tabs, UnstyledButton } from "@mantine/core";
import { IconArrowLeft, IconChevronRight, type Icon as Glyph } from "@tabler/icons-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { usePhone } from "@/lib/screen";

export interface SideTab<T extends string> {
  id: T;
  label: string;
  icon: Glyph;
}

/**
 * The menu of a window or of a screen that has several pages (ADR-0299), as the one of My Bragnan and of
 * Administration: beside what it opens on a wide screen; on a phone a list, then what was pressed in the whole
 * window with the way back. Nothing else makes a menu with tabs (`sideTabs.test.ts`).
 */
export function SideTabs<T extends string>({
  label,
  tabs,
  value,
  onChange,
  children,
}: {
  /** What these are the pages of: the name of the menu, and of the way back to it. */
  label: string;
  tabs: readonly SideTab<T>[];
  /** What is open. `null`: nobody chose yet, so a phone shows the list and a wide screen the first one. */
  value: T | null;
  /** `null`: back to the list, on a phone. */
  onChange: (id: T | null) => void;
  children: (id: T) => ReactNode;
}) {
  const phone = usePhone();
  const first = tabs[0]!.id;
  // An address may say nothing of the first one: pressing it in the list opens it all the same.
  const [inFirst, setInFirst] = useState(false);
  const shown = value !== null && tabs.some((tab) => tab.id === value) ? value : first;
  const listed = phone && value === null && !inFirst;
  const list = useRef<HTMLElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  // What was pressed is gone: the keyboard and a reader go on from what took its place.
  const pressed = useRef(false);
  const left = useRef<T>(first);
  useEffect(() => {
    if (!pressed.current) return;
    pressed.current = false;
    if (listed) list.current?.querySelector<HTMLElement>(`[data-section="${left.current}"]`)?.focus();
    else title.current?.focus({ preventScroll: true });
  }, [listed, shown]);
  const open = (id: T) => {
    pressed.current = true;
    setInFirst(id === first);
    onChange(id);
  };
  const back = () => {
    pressed.current = true;
    left.current = shown;
    setInFirst(false);
    onChange(null);
  };

  if (listed)
    return (
      <nav ref={list} aria-label={label}>
        <ul data-menu className="m-0 list-none overflow-hidden rounded-2xl border border-line bg-surface p-0">
          {tabs.map(({ id, label: name, icon: Icon }) => (
            <li key={id} className="border-t border-line first:border-t-0">
              <UnstyledButton className="section-row" data-section={id} onClick={() => open(id)}>
                <Icon size={19} stroke={1.6} className="shrink-0 text-accent" aria-hidden="true" />
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">{name}</span>
                <IconChevronRight size={16} className="shrink-0 text-muted" aria-hidden="true" />
              </UnstyledButton>
            </li>
          ))}
        </ul>
      </nav>
    );

  if (phone)
    return (
      <div className="flex min-w-0 flex-col gap-4">
        <div className="flex flex-col items-start gap-1">
          <UnstyledButton className="menu-back -ms-3" onClick={back}>
            <IconArrowLeft size={16} className="shrink-0" aria-hidden="true" />
            {label}
          </UnstyledButton>
          <h3 ref={title} tabIndex={-1} className="m-0 text-[17px] font-semibold leading-tight outline-none">
            {tabs.find((tab) => tab.id === shown)?.label}
          </h3>
        </div>
        {children(shown)}
      </div>
    );

  return (
    <Tabs
      value={shown}
      onChange={(id) => id && onChange(id as T)}
      variant="pills"
      radius="md"
      orientation="vertical"
      keepMounted={false}
      className="side-tabs"
      classNames={{ panel: "min-w-0 ps-5" }}
      styles={{
        // Names may take two lines: in some languages they are twice as long as in English.
        tabLabel: { textAlign: "start", overflowWrap: "break-word", minWidth: 0, flex: 1 },
        tab: { padding: "7px 12px", fontSize: 13, whiteSpace: "normal", lineHeight: 1.3 },
        list: { gap: 2, flexWrap: "nowrap" },
      }}
    >
      <div className="side-tabs-menu w-[190px] shrink-0 border-e border-line pe-4">
        <Tabs.List data-views aria-label={label}>
          {tabs.map(({ id, label: name, icon: Icon }) => (
            <Tabs.Tab key={id} value={id} leftSection={<Icon size={16} aria-hidden="true" />}>
              {name}
            </Tabs.Tab>
          ))}
        </Tabs.List>
      </div>
      <Tabs.Panel key={shown} value={shown}>
        {children(shown)}
      </Tabs.Panel>
    </Tabs>
  );
}
