"use client";

import { Button } from "@mantine/core";
import dynamic from "next/dynamic";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useShownLayout } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { LayoutSketch } from "./LayoutSketch";

const LayoutsWindow = dynamic(() => import("./LayoutsWindow"));

const WINDOW = { panel: "account", section: "general", view: "layouts" } as const;

/** My Bragnan → Profile: how the home screen is arranged on this account's browsers, and choosing another. */
export function HomeLayout() {
  const t = useTranslations("settings.layout");
  const { layout } = useShownLayout();
  const route = useUi((s) => s.route);
  const go = useUi((s) => s.go);
  // In the setup assistant the panel is not the one of the address: the window opens over it.
  const [here, setHere] = useState(false);
  const inPanel = route.panel === "account" && route.section === "general";
  const opened = here || (inPanel && route.view === "layouts");
  const close = () => {
    setHere(false);
    if (inPanel) go({ panel: "account", section: "general" }, { replace: true });
  };
  return (
    <div className="mb-4 flex flex-col gap-2.5" data-testid="home-layout">
      <div>
        <h4 className="m-0 text-sm font-medium">{t("label")}</h4>
        <p className="m-0 text-xs text-muted">{t("about")}</p>
      </div>
      <div className="flex items-center gap-3">
        <div className="w-[116px] shrink-0">
          <LayoutSketch layout={layout} />
        </div>
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
          <b className="text-[13px] font-medium">{t(`names.${layout.id}`)}</b>
          <Button size="xs" variant="default" onClick={() => (inPanel ? go(WINDOW) : setHere(true))}>
            {t("change")}
          </Button>
        </div>
      </div>
      <LayoutsWindow opened={opened} onClose={close} />
    </div>
  );
}
