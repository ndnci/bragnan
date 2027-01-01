"use client";

import { Tabs } from "@mantine/core";
import { IconDatabase, IconHistory, IconPalette, IconShare2 } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { isOwn, type Page } from "@/lib/pages";
import { FormModal } from "../FormModal";
import { DataOfPage } from "./DataOfPage";
import { History } from "./History";
import { PageLooks } from "./PageForm";
import { Sharing } from "./SharePage";

const TABS = { looks: IconPalette, data: IconDatabase, history: IconHistory, sharing: IconShare2 } as const;
export type PageTab = keyof typeof TABS;

/** Everything a page can be told, in one window: how it looks, the data its widgets share, what it was before, and who sees it. */
export function PageSettings({
  page,
  tab: first = "looks",
  onClose,
}: {
  page: Page;
  tab?: PageTab;
  onClose: () => void;
}) {
  const t = useTranslations("pages.settings");
  const [tab, setTab] = useState<PageTab>(first);
  const tabs = (Object.keys(TABS) as PageTab[]).filter((id) => id !== "sharing" || isOwn(page));
  return (
    <FormModal opened onClose={onClose} title={t("title")} size="lg">
      <Tabs value={tab} onChange={(v) => v && setTab(v as PageTab)} keepMounted={false}>
        <Tabs.List data-views className="flex-nowrap overflow-x-auto">
          {tabs.map((id) => {
            const Glyph = TABS[id];
            return (
              <Tabs.Tab key={id} value={id} leftSection={<Glyph size={16} aria-hidden="true" />}>
                {t(`tabs.${id}`)}
              </Tabs.Tab>
            );
          })}
        </Tabs.List>
        <div className="pt-5">
          <Tabs.Panel value="looks">
            <PageLooks page={page} onClose={onClose} />
          </Tabs.Panel>
          <Tabs.Panel value="data">
            <DataOfPage page={page} />
          </Tabs.Panel>
          <Tabs.Panel value="history">
            <History page={page} />
          </Tabs.Panel>
          <Tabs.Panel value="sharing">
            <Sharing page={page} onClose={onClose} />
          </Tabs.Panel>
        </div>
      </Tabs>
    </FormModal>
  );
}
