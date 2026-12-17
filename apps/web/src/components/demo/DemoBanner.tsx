"use client";

// What the static demo adds to the page (ADR-0047): it says the data is fictional, switches between
// the two demo accounts and suggests the requests it can answer.

import { Anchor, Button, CloseButton, Group, Menu, Paper, Text } from "@mantine/core";
import { IconChevronDown, IconSparkles } from "@tabler/icons-react";
import { suggestions, switchAccount, type AccountName, type DemoData } from "@bragnan/demo";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useUi } from "@/lib/store";
import { InfoBadge } from "../Explain";

const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
// The documentation, where the demo is published next to it (its parent path) unless told otherwise.
const docs = process.env.NEXT_PUBLIC_BRAGNAN_DOCS_URL ?? base.replace(/[^/]*$/, "");

export function DemoBanner({ data, account }: { data: DemoData; account: AccountName }) {
  const t = useTranslations("demo");
  const [hidden, setHidden] = useState(false);
  const draftRequest = useUi((s) => s.draftRequest);
  const requests = suggestions(data);
  const accounts: AccountName[] = ["lived", "fresh"];
  const name = (a: AccountName) => (a === "lived" ? t("accountLived") : t("accountFresh"));

  // A small note in the corner, never over the composer (globals.css places it).
  if (hidden) return null;
  return (
    <Paper
      role="region"
      aria-label={t("badge")}
      shadow="md"
      radius="lg"
      withBorder
      p="sm"
      className="demo-note"
    >
      <Group gap="xs" wrap="nowrap" align="flex-start">
        <InfoBadge info={t("notice")} variant="light" color="grape" style={{ flex: "none" }}>
          {t("badge")}
        </InfoBadge>
        <Text size="xs" c="dimmed" style={{ flex: 1, minWidth: 0 }}>
          {t("notice")}
        </Text>
        <CloseButton size="xs" aria-label={t("hide")} onClick={() => setHidden(true)} />
      </Group>
      <Group gap="xs" mt="xs">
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
              <Menu.Item
                key={a}
                disabled={a === account}
                data-reason-shown
                rightSection={a === account ? <span className="text-xs">{t("current")}</span> : undefined}
                onClick={() => switchAccount(a)}
              >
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
                <Menu.Item key={r} onClick={() => draftRequest(r)}>
                  {r}
                </Menu.Item>
              ))}
            </Menu.Dropdown>
          </Menu>
        )}
        <Anchor size="xs" href={`${docs}operations/install`} style={{ flex: "none", whiteSpace: "nowrap" }}>
          {t("install")}
        </Anchor>
      </Group>
    </Paper>
  );
}
