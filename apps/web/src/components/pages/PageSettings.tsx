"use client";

import { IconDatabase, IconHistory, IconPalette, IconShare2 } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { isOwn, type Page } from "@/lib/pages";
import { usePhone } from "@/lib/screen";
import { FormModal } from "../FormModal";
import { SideTabs } from "../SideTabs";
import { DataOfPage } from "./DataOfPage";
import { History } from "./History";
import { PageLooks } from "./PageForm";
import { Sharing } from "./SharePage";

const TABS = { looks: IconPalette, data: IconDatabase, history: IconHistory, sharing: IconShare2 } as const;
export type PageTab = keyof typeof TABS;

/** Everything a page can be told, in one window: how it looks, the data its widgets share, what it was before, and who sees it. */
export function PageSettings({
  page,
  tab: first,
  onClose,
}: {
  page: Page;
  /** Where it opens; a phone shows the list of them without it. */
  tab?: PageTab;
  onClose: () => void;
}) {
  const t = useTranslations("pages.settings");
  const [tab, setTab] = useState<PageTab | null>(first ?? null);
  const tabs = (Object.keys(TABS) as PageTab[]).filter((id) => id !== "sharing" || isOwn(page));
  return (
    <FormModal opened onClose={onClose} title={t("title")} size={860} fullScreen={usePhone()}>
      <SideTabs
        label={t("title")}
        tabs={tabs.map((id) => ({ id, label: t(`tabs.${id}`), icon: TABS[id] }))}
        value={tab}
        onChange={setTab}
      >
        {(id) =>
          id === "looks" ? (
            <PageLooks page={page} onClose={onClose} />
          ) : id === "data" ? (
            <DataOfPage page={page} />
          ) : id === "history" ? (
            <History page={page} />
          ) : (
            <Sharing page={page} onClose={onClose} />
          )
        }
      </SideTabs>
    </FormModal>
  );
}
