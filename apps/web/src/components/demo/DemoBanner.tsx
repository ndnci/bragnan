"use client";

// What the static demo adds to the page (ADR-0047): it says the data is fictional, switches between
// the two demo accounts and suggests the requests it can answer.

import { Button, CloseButton, Group, Menu, Paper, Text, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconBook2,
  IconBulb,
  IconChevronDown,
  IconDownload,
  IconFlask2,
  IconUser,
} from "@tabler/icons-react";
import { suggestions, switchAccount, type AccountName, type DemoData } from "@bragnan/demo";
import { useMessages, useTranslations } from "next-intl";
import { useCallback, useRef, useState } from "react";
import { keepNote, startsSmall } from "@/lib/demoNote";
import { useUi } from "@/lib/store";
import { WordBadge } from "../Explain";
import { inLanguage, type DemoTexts } from "./requests";

const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
// The documentation, where the demo is published next to it (its parent path) unless told otherwise.
const docs = process.env.NEXT_PUBLIC_BRAGNAN_DOCS_URL ?? base.replace(/[^/]*$/, "");

export function DemoBanner({
  data,
  account,
  english,
}: {
  data: DemoData;
  account: AccountName;
  english: DemoTexts;
}) {
  const t = useTranslations("demo");
  const [small, setSmall] = useState(startsSmall);
  // Opened or made small by the visitor: what they pressed is gone, so its other form has the focus.
  const pressed = useRef(false);
  const resize = (to: boolean) => {
    pressed.current = true;
    keepNote(to);
    setSmall(to);
  };
  const takeFocus = useCallback((button: HTMLButtonElement | null) => {
    if (button && pressed.current) button.focus({ preventScroll: true });
  }, []);
  const draftRequest = useUi((s) => s.draftRequest);
  const shown = (useMessages() as unknown as { demo: DemoTexts }).demo;
  const requests = suggestions(data).map((r) => inLanguage(r, english, shown));
  const accounts: AccountName[] = ["lived", "fresh"];
  const name = (a: AccountName) => (a === "lived" ? t("accountLived") : t("accountFresh"));
  const help = (a: AccountName) => (a === "lived" ? t("accountLivedHelp") : t("accountFreshHelp"));

  // Its words take more lines in some languages: the sphere leaves it the room it really takes.
  const note = useCallback((card: HTMLDivElement | null) => {
    if (!card) return;
    const root = document.documentElement.style;
    const observer = new ResizeObserver(() => root.setProperty("--note-height", `${card.offsetHeight}px`));
    observer.observe(card);
    return () => observer.disconnect();
  }, []);

  // A small card in the corner, never over the composer (globals.css places and draws it), or a round
  // button in its place.
  if (small)
    return (
      <Tooltip label={t("show")} position="right">
        <UnstyledButton
          ref={takeFocus}
          className="demo-pill"
          aria-label={t("show")}
          onClick={() => resize(false)}
        >
          <IconFlask2 size={20} stroke={1.8} aria-hidden="true" />
        </UnstyledButton>
      </Tooltip>
    );
  return (
    <Paper ref={note} role="region" aria-label={t("badge")} radius="lg" p="sm" className="demo-note">
      <Group gap={10} wrap="nowrap" align="flex-start">
        <span className="grid size-7 flex-none place-items-center rounded-full bg-accent/15 text-accent">
          <IconFlask2 size={16} stroke={1.8} aria-hidden="true" />
        </span>
        <Text size="xs" c="dimmed" lh={1.45} style={{ flex: 1, minWidth: 0 }}>
          {t("notice")}
        </Text>
        <Tooltip label={t("hide")}>
          <CloseButton ref={takeFocus} size="sm" aria-label={t("hide")} onClick={() => resize(true)} />
        </Tooltip>
      </Group>
      <Group gap={6} mt={10} justify="center">
        <Menu position="top" withinPortal>
          <Menu.Target>
            <Button
              size="compact-xs"
              variant="subtle"
              color="gray"
              leftSection={<IconUser size={13} aria-hidden="true" />}
              rightSection={<IconChevronDown size={12} aria-hidden="true" />}
            >
              {name(account)}
            </Button>
          </Menu.Target>
          <Menu.Dropdown maw={320}>
            <Menu.Label>{t("account")}</Menu.Label>
            {accounts.map((a) => (
              <Menu.Item
                key={a}
                disabled={a === account}
                data-reason-shown
                // Chosen, not out of reach: as readable as the other one.
                style={a === account ? { opacity: 1 } : undefined}
                onClick={() => switchAccount(a)}
              >
                <span className="flex items-center justify-between gap-3">
                  <span className="text-sm font-medium text-ink">{name(a)}</span>
                  {a === account && (
                    <WordBadge size="sm" variant="light" color="accent">
                      {t("current")}
                    </WordBadge>
                  )}
                </span>
                <span className="mt-0.5 block text-xs leading-snug text-muted">{help(a)}</span>
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
        {requests.length > 0 && (
          <Menu position="top" withinPortal>
            <Menu.Target>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                leftSection={<IconBulb size={13} aria-hidden="true" />}
                rightSection={<IconChevronDown size={12} aria-hidden="true" />}
              >
                {t("tryAsking")}
              </Button>
            </Menu.Target>
            <Menu.Dropdown maw={320}>
              {requests.map((r) => (
                <Menu.Item key={r} onClick={() => draftRequest(r)}>
                  {r}
                </Menu.Item>
              ))}
            </Menu.Dropdown>
          </Menu>
        )}
      </Group>
      <Group gap={8} mt={10} justify="center">
        <Button
          component="a"
          href={docs}
          size="compact-sm"
          variant="default"
          leftSection={<IconBook2 size={15} aria-hidden="true" />}
        >
          {t("docs")}
        </Button>
        <Button
          component="a"
          href={`${docs}operations/install`}
          size="compact-sm"
          variant="gradient"
          gradient={{ from: "accent.5", to: "accent.7", deg: 135 }}
          leftSection={<IconDownload size={15} aria-hidden="true" />}
        >
          {t("install")}
        </Button>
      </Group>
    </Paper>
  );
}
