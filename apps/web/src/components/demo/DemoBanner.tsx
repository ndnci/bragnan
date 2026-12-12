"use client";

// What the static demo adds to the page (ADR-0047): it says the data is fictional, switches between
// the two demo accounts and suggests the requests it can answer.

import { Anchor, Badge, Button, Group, Menu, Paper, Text } from "@mantine/core";
import { IconChevronDown, IconSparkles } from "@tabler/icons-react";
import { suggestions, switchAccount, type AccountName, type DemoData } from "@bragnan/demo";
import { useTranslations } from "next-intl";
import { useUi } from "@/lib/store";

const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
// The documentation, where the demo is published next to it (its parent path) unless told otherwise.
const docs = process.env.NEXT_PUBLIC_BRAGNAN_DOCS_URL ?? base.replace(/[^/]*$/, "");

export function DemoBanner({ data, account }: { data: DemoData; account: AccountName }) {
  const t = useTranslations("demo");
  const setComposerText = useUi((s) => s.setComposerText);
  const closePanel = useUi((s) => s.closePanel);
  const requests = suggestions(data);
  const accounts: AccountName[] = ["lived", "fresh"];
  const name = (a: AccountName) => (a === "lived" ? t("accountLived") : t("accountFresh"));

  return (
    <Paper
      role="region"
      aria-label={t("badge")}
      shadow="md"
      radius="xl"
      withBorder
      px="sm"
      py={6}
      style={{
        position: "fixed",
        left: "50%",
        transform: "translateX(-50%)",
        bottom: "calc(env(safe-area-inset-bottom) + 6.5rem)",
        zIndex: 250,
        width: "max-content",
        maxWidth: "calc(100vw - 1.5rem)",
      }}
    >
      <Group gap="xs" wrap="nowrap">
        <Badge variant="light" color="grape" style={{ flex: "none" }}>
          {t("badge")}
        </Badge>
        <Text size="xs" c="dimmed" visibleFrom="sm" style={{ minWidth: 0 }}>
          {t("notice")}
        </Text>
        <Menu position="top" withinPortal>
          <Menu.Target>
            <Button
              size="compact-xs"
              variant="subtle"
              rightSection={<IconChevronDown size={12} />}
              style={{ flex: "none" }}
            >
              {name(account)}
            </Button>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Label>{t("account")}</Menu.Label>
            {accounts.map((a) => (
              <Menu.Item key={a} disabled={a === account} onClick={() => switchAccount(a)}>
                {name(a)}
              </Menu.Item>
            ))}
          </Menu.Dropdown>
        </Menu>
        {requests.length > 0 && (
          <Menu position="top" withinPortal>
            <Menu.Target>
              <Button
                size="compact-xs"
                variant="light"
                leftSection={<IconSparkles size={12} />}
                style={{ flex: "none" }}
              >
                {t("tryAsking")}
              </Button>
            </Menu.Target>
            <Menu.Dropdown maw={320}>
              {requests.map((r) => (
                <Menu.Item
                  key={r}
                  onClick={() => {
                    closePanel();
                    setComposerText(r);
                  }}
                >
                  {r}
                </Menu.Item>
              ))}
            </Menu.Dropdown>
          </Menu>
        )}
        <Anchor
          size="xs"
          href={`${docs}operations/install`}
          visibleFrom="xs"
          style={{ flex: "none", whiteSpace: "nowrap" }}
        >
          {t("install")}
        </Anchor>
      </Group>
    </Paper>
  );
}
