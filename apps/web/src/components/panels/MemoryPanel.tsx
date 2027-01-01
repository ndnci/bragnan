"use client";

import { Switch } from "@mantine/core";
import {
  IconBooks,
  IconBrain,
  IconFileText,
  IconHierarchy3,
  IconMessages,
  IconUsers,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMemoryStatus, useSetPrivateMode } from "@/lib/api";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { type MemoryTab } from "@/lib/routes";
import { InfoBadge } from "../Explain";
import { SideTabs } from "../SideTabs";
import { Documents } from "./memory/Documents";
import { GraphView } from "./memory/GraphView";
import { Knowledge } from "./memory/Knowledge";
import { Memories } from "./memory/Memories";
import { People } from "./memory/People";
import { PrivateRequests } from "./memory/PrivateRequests";
import { Topics } from "./memory/Topics";
import { PanelSkeleton, useNotify } from "./ui";

/** Memory: what the agent knows, where it comes from, and the user's control over it (M-001…M-008). */
export default function MemoryPanel() {
  return (
    <div className="flex flex-col gap-4">
      <StatusBar />
      <PrivateRequests />
      <Sections />
    </div>
  );
}

const PAGES = {
  memories: [IconBrain, Memories],
  topics: [IconMessages, Topics],
  documents: [IconFileText, Documents],
  knowledge: [IconBooks, Knowledge],
  graph: [IconHierarchy3, GraphView],
  people: [IconUsers, People],
} as const satisfies Record<MemoryTab, unknown>;

function Sections() {
  const t = useTranslations("memory");
  const name = useTranslations("menu.items.memory")("label");
  const { tab } = usePanelRoute("memory");
  const go = useUi((s) => s.go);
  usePanelPage(1, tab ?? "memories");
  return (
    <SideTabs
      label={name}
      tabs={(Object.keys(PAGES) as MemoryTab[]).map((id) => ({
        id,
        label: t(`tabs.${id}`),
        icon: PAGES[id][0],
      }))}
      value={tab ?? null}
      onChange={(id) => go({ panel: "memory", tab: id ?? undefined })}
    >
      {(id) => {
        const Shown = PAGES[id][1];
        return <Shown />;
      }}
    </SideTabs>
  );
}

function StatusBar() {
  const t = useTranslations("memory");
  const status = useMemoryStatus();
  const setPrivate = useSetPrivateMode();
  const notify = useNotify();
  if (!status.data) return <PanelSkeleton />;
  const s = status.data;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-line bg-bg px-4 py-3">
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
        <span>{t("counts.items", { count: s.items })}</span>
        <span aria-hidden="true">·</span>
        <span>{t("counts.topics", { count: s.contexts })}</span>
        <span aria-hidden="true">·</span>
        <span>{t("counts.documents", { count: s.sources })}</span>
        <span aria-hidden="true">·</span>
        <span>{t("counts.people", { count: s.people })}</span>
        {s.to_review > 0 && (
          <InfoBadge info={t("counts.reviewInfo")} size="sm" color="yellow" variant="light">
            {t("counts.review", { count: s.to_review })}
          </InfoBadge>
        )}
        <InfoBadge
          info={t(`searchInfo.${s.search === "hybrid" ? "hybrid" : "lexical"}`)}
          size="sm"
          variant="light"
          color={s.search === "hybrid" ? "accent" : "gray"}
        >
          {t(`search.${s.search === "hybrid" ? "hybrid" : "lexical"}`)}
        </InfoBadge>
      </div>
      <Switch
        size="sm"
        color="accent"
        checked={s.private_mode}
        disabled={setPrivate.isPending}
        label={t("private.label")}
        description={s.private_mode ? t("private.on") : t("private.off")}
        onChange={(e) =>
          setPrivate.mutate(e.currentTarget.checked, {
            onError: notify.error,
          })
        }
      />
    </div>
  );
}
