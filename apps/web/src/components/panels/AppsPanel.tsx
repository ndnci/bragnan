"use client";

import { SegmentedControl } from "@mantine/core";
import { IconPuzzle } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { appFileUrl, useApps, type App } from "@/lib/api";
import { useUi } from "@/lib/store";
import { InfoBadge } from "../Explain";
import { AppAdmin } from "./apps/AppAdmin";
import { PythonAppsCard } from "./apps/PythonAppsCard";
import { AppDetails } from "./apps/AppDetails";
import { DraftsView } from "./apps/DraftsView";
import { PublishView } from "./apps/PublishView";
import { RegistriesCard } from "./apps/RegistriesCard";
import { SkillsView } from "./apps/SkillsView";
import { appName, localized } from "./apps/text";
import { Card, Empty, PanelSkeleton } from "./ui";

/** Apps and skills: what extends the agent, with code (apps) or without (skills). */
type View = "apps" | "drafts" | "skills" | "publish";

export default function AppsPanel() {
  const t = useTranslations("apps");
  const focusSubmission = useUi((s) => s.focusSubmission);
  const focusDraft = useUi((s) => s.focusDraft);
  const [view, setView] = useState<View>(focusSubmission ? "publish" : focusDraft ? "drafts" : "apps");
  // A notification about a submission opens Publish, one about a draft opens Drafts (adjusted
  // while rendering, not in an effect).
  const [seen, setSeen] = useState(focusSubmission);
  if (focusSubmission !== seen) {
    setSeen(focusSubmission);
    if (focusSubmission) setView("publish");
  }
  const [seenDraft, setSeenDraft] = useState(focusDraft);
  if (focusDraft !== seenDraft) {
    setSeenDraft(focusDraft);
    if (focusDraft) setView("drafts");
  }
  return (
    <div className="flex flex-col gap-4">
      <SegmentedControl
        data-views
        value={view}
        onChange={(v) => setView(v as View)}
        data={[
          { value: "apps", label: t("tabs.apps") },
          { value: "drafts", label: t("tabs.drafts") },
          { value: "skills", label: t("tabs.skills") },
          { value: "publish", label: t("tabs.publish") },
        ]}
        className="self-start"
      />
      {view === "apps" ? (
        <Apps />
      ) : view === "drafts" ? (
        <DraftsView />
      ) : view === "skills" ? (
        <SkillsView />
      ) : (
        <PublishView />
      )}
    </div>
  );
}

/** Apps (W-013): the person's installed apps, the instance catalogue, and its administration. */
function Apps() {
  const t = useTranslations("apps");
  const apps = useApps();
  const focus = useUi((s) => s.focusApp);
  const setFocus = useUi((s) => s.setFocusApp);

  if (!apps.data)
    return (
      <div className="flex flex-col gap-4">
        <PanelSkeleton rows={2} />
        <PanelSkeleton rows={3} />
      </div>
    );

  const current = apps.data.apps.find((a) => a.app_id === focus);
  if (current) return <AppDetails app={current} admin={apps.data.admin} onBack={() => setFocus(null)} />;

  const installed = apps.data.apps.filter((a) => a.installed);
  const available = apps.data.apps.filter((a) => !a.installed);
  return (
    <div className="flex flex-col gap-4">
      <Card id="apps-installed" title={t("installed.title")} intro={t("installed.intro")}>
        {installed.length === 0 ? (
          <Empty>{t("installed.empty")}</Empty>
        ) : (
          <AppList apps={installed} label={t("installed.title")} onOpen={setFocus} />
        )}
      </Card>
      <Card id="apps-catalogue" title={t("catalogue.title")} intro={t("catalogue.intro")}>
        {available.length === 0 ? (
          <Empty>{apps.data.admin ? t("catalogue.emptyAdmin") : t("catalogue.empty")}</Empty>
        ) : (
          <AppList apps={available} label={t("catalogue.title")} onOpen={setFocus} />
        )}
      </Card>
      {apps.data.admin && <RegistriesCard />}
      {apps.data.admin && <PythonAppsCard />}
      {apps.data.admin && <AppAdmin list={apps.data} />}
    </div>
  );
}

function AppList({ apps, label, onOpen }: { apps: App[]; label: string; onOpen: (id: string) => void }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={label}>
      {apps.map((a) => {
        const blocked = a.installed?.blocked ?? a.latest.blocked;
        return (
          <li key={a.app_id}>
            <button
              type="button"
              onClick={() => onOpen(a.app_id)}
              className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-left"
            >
              <AppIcon app={a} />
              <span className="min-w-0 flex-1">
                <span className="block text-sm">{appName(a, locale)}</span>
                <span className="block truncate text-xs text-muted">{localized(a.description, locale)}</span>
              </span>
              <span className="flex flex-wrap items-center justify-end gap-1">
                {blocked && (
                  <InfoBadge info={t("badgesInfo.blocked")} size="xs" variant="light" color="red">
                    {t("badges.blocked")}
                  </InfoBadge>
                )}
                {a.installed && !a.installed.enabled && (
                  <InfoBadge info={t("badgesInfo.off")} size="xs" variant="light" color="gray">
                    {t("badges.off")}
                  </InfoBadge>
                )}
                {a.installed?.update && (
                  <InfoBadge info={t("badgesInfo.update")} size="xs" variant="light" color="accent">
                    {t("badges.update")}
                  </InfoBadge>
                )}
                <span className="text-xs text-muted">{a.installed?.version ?? a.latest.version}</span>
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

export function AppIcon({ app, size = 32 }: { app: App; size?: number }) {
  if (!app.icon)
    return (
      <span
        className="grid shrink-0 place-items-center rounded-lg border border-line bg-bg text-accent"
        style={{ width: size, height: size }}
      >
        <IconPuzzle size={size * 0.55} stroke={1.5} aria-hidden="true" />
      </span>
    );
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img
      src={appFileUrl(app.latest.checksum, app.icon)}
      alt=""
      width={size}
      height={size}
      className="shrink-0 rounded-lg"
    />
  );
}
